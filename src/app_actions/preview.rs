use super::*;

impl AppWindow {
    // === Preview loading ===

    pub(crate) fn load_preview_content(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        use crate::storage::preview_service;
        use crate::ui::views::main_view::{ImagePreviewInfo, PreviewContent, SvgPreviewInfo};

        // Reset scroll positions and active video playback when switching preview item
        self.state.main_view.side_pane_bouncy_scroll.set_immediate_offset(0.0);
        self.state
            .main_view
            .side_pane_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));
        self.state.main_view.peek_bouncy_scroll.set_immediate_offset(0.0);
        self.state
            .main_view
            .peek_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));
        self.state.main_view.video_playing = false;
        self.state.main_view.video_progress = 0.0;
        self.state.main_view.video_frame = None;
        self.state.video_player = None;
        self.state.main_view.office_preview.hide();

        // Determine directory status and cached file size from already-loaded pane items (zero UI-thread I/O).
        let active_focus = self.state.active_pane_focus();
        let matched_item = self
            .state
            .pane_view(active_focus)
            .items
            .iter()
            .chain(self.state.main_view.items.iter())
            .find(|i| i.path == path);
        let is_known_dir = matched_item
            .map(|i| matches!(i.file_type, crate::storage::storage::FileType::Directory))
            .unwrap_or(false);
        let cached_item_size = matched_item.map(|i| i.size).unwrap_or(0);

        // If `path` is a virtual entry inside an archive, handle folder vs single-file preview
        if let Some((arch_path, inner_rel)) =
            crate::storage::archive_service::ArchiveService::split_archive_path(path.as_path())
            && !inner_rel.is_empty()
        {
            if is_known_dir {
                self.state.main_view.preview_content = PreviewContent::None;
                self.state.main_view.preview_text =
                    Some(format!("Folder inside archive: {}", inner_rel));
                cx.notify();
                return;
            }
            self.state.main_view.preview_request_id =
                self.state.main_view.preview_request_id.wrapping_add(1);
            let req_id = self.state.main_view.preview_request_id;
            self.state.main_view.preview_text =
                Some("Extracting entry for preview...".to_string());
            let weak = cx.weak_entity();
            let mut async_cx = cx.to_async();
            let bg = cx.background_executor().spawn(async move {
                crate::storage::archive_service::ArchiveService::extract_single_entry_to_temp(
                    &arch_path,
                    &inner_rel,
                    32 * 1024 * 1024,
                    None,
                )
            });
            cx.foreground_executor()
                .spawn(async move {
                    let res = bg.await;
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        match res {
                            Ok(temp_path) => {
                                this.load_preview_content(FilesPath::new(temp_path), cx);
                            }
                            Err(e) => {
                                this.state.main_view.preview_content = PreviewContent::None;
                                this.state.main_view.preview_text =
                                    Some(format!("Cannot preview entry: {}", e));
                                cx.notify();
                            }
                        }
                    });
                })
                .detach();
            return;
        }

        // If `path` is a known directory, load rich folder contents preview!
        if is_known_dir {
            self.load_folder_preview(path, cx);
            return;
        }

        self.state.main_view.preview_request_id =
            self.state.main_view.preview_request_id.wrapping_add(1);
        let req_id = self.state.main_view.preview_request_id;

        let file_name_lower = path
            .as_path()
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        // Pure string extension + MIME lookup (zero disk I/O on the UI thread).
        let ext = path
            .as_path()
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let mime_type = mime_guess::from_path(path.as_path())
            .first_or_octet_stream()
            .essence_str()
            .to_string();
        self.state.main_view.details_cache.mime_type = Some(mime_type);

        // Check special extensionless / filename-keyed files first (Dockerfile, Makefile, CMakeLists.txt, .gitignore, etc.)
        if matches!(
            file_name_lower.as_str(),
            "dockerfile"
                | "makefile"
                | "cmakelists.txt"
                | "justfile"
                | "vagrantfile"
                | "procfile"
                | "gemfile"
                | "rakefile"
        ) {
            self.state.main_view.preview_content = PreviewContent::Code {
                language: file_name_lower,
            };
            self.load_text_preview(path, req_id, true, cx);
            return;
        }

        if crate::storage::archive_service::ArchiveService::is_supported_archive(path.as_path()) {
            self.load_archive_preview(path, req_id, cx);
            return;
        }

        match ext.as_str() {
            // Markdown & Markup Docs
            "md" | "markdown" | "mdx" | "rst" | "adoc" => {
                self.state.main_view.preview_content = PreviewContent::Markdown;
                self.load_text_preview(path, req_id, false, cx);
            }

            // HTML / Web Documents
            "html" | "htm" | "xhtml" => {
                self.state.main_view.preview_content = PreviewContent::Html;
                self.load_text_preview(path, req_id, false, cx);
            }

            // Rich Text Format
            "rtf" => {
                self.state.main_view.preview_content = PreviewContent::RichText;
                self.load_text_preview(path, req_id, false, cx);
            }

            // Tabular Data (CSV / TSV) -> Spreadsheet Table Preview
            "csv" | "tsv" => {
                let delimiter = if ext == "tsv" { '\t' } else { ',' };
                let kind_label = if ext == "tsv" { "TSV" } else { "CSV" }.to_string();
                self.state.main_view.preview_text = Some("Loading table preview...".to_string());
                self.state.main_view.preview_content = PreviewContent::CsvTable {
                    headers: Vec::new(),
                    rows: Vec::new(),
                    total_rows: 0,
                    delimiter,
                    kind: kind_label,
                };
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_csv_preview(&path_clone, delimiter)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok((headers, rows, total_rows)) = res {
                                    this.state.main_view.preview_text = Some(format!(
                                        "{} columns \u{00D7} {} rows",
                                        headers.len(),
                                        total_rows
                                    ));
                                    this.state.main_view.preview_content = PreviewContent::CsvTable {
                                        headers,
                                        rows,
                                        total_rows,
                                        delimiter,
                                        kind: if delimiter == '\t' {
                                            "TSV".to_string()
                                        } else {
                                            "CSV".to_string()
                                        },
                                    };
                                } else {
                                    this.state.main_view.preview_text =
                                        Some("Unable to parse CSV/TSV file.".to_string());
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Vector Graphics (.svg / .svgz) -> resvg + tiny-skia rasterizer + XML source
            "svg" | "svgz" => {
                self.state.main_view.preview_text = Some("Rendering SVG vector preview...".to_string());
                self.state.main_view.preview_content = PreviewContent::Svg(SvgPreviewInfo::default());
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_svg_preview(&path_clone)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok(info) = res {
                                    this.state.main_view.preview_text = Some(info.xml_snippet.clone());
                                    this.state.main_view.preview_content = PreviewContent::Svg(info);
                                } else {
                                    this.state.main_view.preview_text =
                                        Some("Unable to render SVG vector file.".to_string());
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Wide Programming Languages & Configs -> Syntax-Highlighted Code Preview
            "rs" | "py" | "pyw" | "pyi" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts"
            | "tsx" | "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hxx" | "cs" | "go" | "java"
            | "kt" | "kts" | "swift" | "rb" | "php" | "scala" | "r" | "lua" | "pl" | "pm"
            | "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1" | "bat" | "cmd" | "sql"
            | "graphql" | "gql" | "proto" | "vue" | "svelte" | "astro" | "dart" | "zig" | "nim"
            | "ex" | "exs" | "erl" | "hs" | "ml" | "mli" | "clj" | "lisp" | "scm" | "vim"
            | "cmake" | "gradle" | "glsl" | "hlsl" | "wgsl" | "css" | "scss" | "sass" | "less"
            | "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "xml" | "plist" | "xaml"
            | "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf" | "config" | "env"
            | "properties" | "gitignore" | "gitattributes" | "editorconfig" | "npmrc" | "lock"
            | "tex" | "bib" | "nix" | "tf" | "hcl" | "prisma" | "sol" | "asm" | "s" | "diff"
            | "patch" | "reg" | "inf" | "desktop" | "service" | "dockerfile" | "ipynb"
            | "pem" | "crt" | "cer" | "csproj" | "fsproj" | "vbproj" | "sln" | "props"
            | "targets" | "nuspec" | "sbt" | "cabal" | "gleam" | "odin" | "sv" | "vhd"
            | "vhdl" | "tcl" | "awk" | "sed" | "just" | "mk" | "bazel" | "bzl" | "star" => {
                let lang = match ext.as_str() {
                    "rs" => "rust",
                    "py" | "pyw" | "pyi" => "python",
                    "js" | "mjs" | "cjs" | "jsx" => "javascript",
                    "ts" | "mts" | "cts" | "tsx" => "typescript",
                    "c" | "h" => "c",
                    "cpp" | "cc" | "cxx" | "hpp" | "hxx" => "c++",
                    "cs" => "c#",
                    "go" => "go",
                    "java" => "java",
                    "kt" | "kts" => "kotlin",
                    "swift" => "swift",
                    "rb" => "ruby",
                    "php" => "php",
                    "sh" | "bash" | "zsh" | "fish" => "shell",
                    "ps1" | "psm1" => "powershell",
                    "json" | "jsonc" | "json5" | "jsonl" | "ndjson" => "json",
                    "xml" | "plist" | "xaml" => "xml",
                    "yaml" | "yml" => "yaml",
                    "toml" | "ini" | "cfg" | "conf" | "config" | "lock" => "toml",
                    other => other,
                };
                self.state.main_view.preview_content = PreviewContent::Code {
                    language: lang.to_string(),
                };
                self.load_text_preview(path, req_id, true, cx);
            }

            // Plain text, logs, subtitles, playlists, calendars & vCards
            "txt" | "log" | "out" | "err" | "nfo" | "sub" | "srt" | "vtt" | "ass" | "ssa"
            | "cue" | "m3u" | "m3u8" | "vcf" | "ics" | "lic" | "license" => {
                self.state.main_view.preview_content = PreviewContent::Text(String::new());
                self.load_text_preview(path, req_id, false, cx);
            }

            // Email (.eml) -> parsed headers + body Markdown summary
            "eml" => {
                self.state.main_view.preview_text = Some("Parsing email...".to_string());
                self.state.main_view.preview_content = PreviewContent::Markdown;
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let bg = cx
                    .background_executor()
                    .spawn(async move { preview_service::extract_eml_preview(&path_clone) });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(md) => {
                                        this.state.main_view.preview_text = Some(md);
                                        this.state.main_view.preview_content =
                                            PreviewContent::Markdown;
                                    }
                                    Err(e) => {
                                        this.state.main_view.preview_text =
                                            Some(format!("Unable to parse email: {}", e));
                                        this.state.main_view.preview_content =
                                            PreviewContent::Text(String::new());
                                    }
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // BitTorrent (.torrent) -> bencode metadata + file list summary
            "torrent" => {
                self.state.main_view.preview_text = Some("Parsing torrent metadata...".to_string());
                self.state.main_view.preview_content = PreviewContent::Markdown;
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let bg = cx
                    .background_executor()
                    .spawn(async move { preview_service::extract_torrent_preview(&path_clone) });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(md) => {
                                        this.state.main_view.preview_text = Some(md);
                                        this.state.main_view.preview_content =
                                            PreviewContent::Markdown;
                                    }
                                    Err(e) => {
                                        this.state.main_view.preview_text =
                                            Some(format!("Unable to parse torrent: {}", e));
                                        this.state.main_view.preview_content =
                                            PreviewContent::Text(String::new());
                                    }
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // 3D Models (.obj, .stl, .gltf, .glb) -> geometry/scene metadata summary
            "obj" | "stl" | "gltf" | "glb" => {
                self.state.main_view.preview_text = Some("Inspecting 3D model...".to_string());
                self.state.main_view.preview_content = PreviewContent::Markdown;
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_3d_model_preview(&path_clone, &ext_clone)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(md) => {
                                        this.state.main_view.preview_text = Some(md);
                                        this.state.main_view.preview_content =
                                            PreviewContent::Markdown;
                                    }
                                    Err(e) => {
                                        this.state.main_view.preview_text =
                                            Some(format!("Unable to inspect 3D model: {}", e));
                                        this.state.main_view.preview_content =
                                            PreviewContent::Text(String::new());
                                    }
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Excel workbooks: real cell grid (up to 1000 rows), scrollable both ways
            "xlsx" => {
                self.state.main_view.preview_text = Some("Loading spreadsheet...".to_string());
                self.state.main_view.preview_content = PreviewContent::CsvTable {
                    headers: Vec::new(),
                    rows: Vec::new(),
                    total_rows: 0,
                    delimiter: ',',
                    kind: "XLSX".to_string(),
                };
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_xlsx_table_preview(&path_clone)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok((label, _sheets, headers, rows, total)) = res {
                                    this.state.main_view.preview_text = Some(format!(
                                        "{} columns \u{00D7} {} rows",
                                        headers.len(),
                                        total
                                    ));
                                    this.state.main_view.preview_content = PreviewContent::CsvTable {
                                        headers,
                                        rows,
                                        total_rows: total,
                                        delimiter: ',',
                                        kind: label,
                                    };
                                } else {
                                    this.state.main_view.preview_text =
                                        Some("Unable to read worksheet data.".to_string());
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // PowerPoint: real slide images (shapes, images, theme, fonts).
            "pptx" => {
                self.state.main_view.preview_text = Some("Rendering slides...".to_string());
                self.state.main_view.preview_content = PreviewContent::Office {
                    pages: Vec::new(),
                    label: "Slide".to_string(),
                };
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    let cache_dir = crate::app_state::icons_cache_dir();
                    let key = crate::app_state::disk_cache_key(&path_clone);
                    preview_service::render_pptx_pages(&path_clone, &cache_dir, &key, 12)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(pages) if !pages.is_empty() => {
                                        this.state.main_view.preview_text = None;
                                        this.state.main_view.preview_content =
                                            PreviewContent::Office {
                                                pages,
                                                label: "Slide".to_string(),
                                            };
                                    }
                                    _ => {
                                        this.state.main_view.preview_text = Some(
                                            "Unable to render this presentation.".to_string(),
                                        );
                                        this.state.main_view.preview_content =
                                            PreviewContent::None;
                                    }
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Word / ODF / EPUB: structured Markdown (headings, bold/italic,
            // lists, tables). DOCX goes through the BetterOffice facade first.
            "docx" | "odt" | "epub" => {
                self.state.main_view.preview_text = Some("Loading document preview...".to_string());
                self.state.main_view.preview_content = PreviewContent::Markdown;
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_office_markdown(&path_clone, &ext_clone)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(md) => {
                                        this.state.main_view.preview_text = Some(md);
                                        this.state.main_view.preview_content =
                                            PreviewContent::Markdown;
                                    }
                                    Err(_) => {
                                        this.state.main_view.preview_text = Some(
                                            "Unable to extract document text.".to_string(),
                                        );
                                        this.state.main_view.preview_content =
                                            PreviewContent::Text(String::new());
                                    }
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Office containers without a dedicated handler (.xlsm, .xls, .ods, .odp):
            // visual sheet grid / paginated document preview with rendered page canvas.
            "xlsm" | "xls" | "ods" | "odp" => {
                self.state.main_view.preview_text = None;
                self.state.main_view.preview_content = PreviewContent::OfficeVisual(
                    crate::ui::views::main_view::OfficePreviewInfo::default(),
                );
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_office_visual_preview(&path_clone, &ext_clone, 0)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok(info) = res {
                                    this.state.main_view.preview_content =
                                        PreviewContent::OfficeVisual(info);
                                } else {
                                    this.state.main_view.preview_text =
                                        Some("Unable to render Office document preview.".to_string());
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // SQLite Databases (.sqlite, .sqlite3, .db)
            "sqlite" | "sqlite3" | "db" => {
                self.state.main_view.preview_text = Some("Inspecting SQLite schema...".to_string());
                self.state.main_view.preview_content = PreviewContent::Database {
                    tables: Vec::new(),
                    page_size: 4096,
                };
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    match preview_service::extract_sqlite_preview(&path_clone) {
                        Ok((tables, page_size)) => Ok(Ok((tables, page_size))),
                        Err(_) => preview_service::extract_binary_hex_preview(&path_clone).map(Err),
                    }
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(Ok((tables, page_size))) => {
                                        this.state.main_view.preview_text =
                                            Some(format!("{} tables", tables.len()));
                                        this.state.main_view.preview_content =
                                            PreviewContent::Database { tables, page_size };
                                    }
                                    Ok(Err((desc, arch, hex_lines))) => {
                                        this.state.main_view.preview_content =
                                            PreviewContent::BinaryHex {
                                                format_description: desc,
                                                arch,
                                                hex_lines,
                                            };
                                    }
                                    Err(_) => {}
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Typography Fonts (.ttf, .otf, .woff, .woff2)
            "ttf" | "otf" | "woff" | "woff2" => {
                let family_name = path
                    .as_path()
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Font".to_string());
                self.state.main_view.preview_content = PreviewContent::Font {
                    family_name,
                    format: ext.to_uppercase(),
                    file_size: cached_item_size,
                };
                self.state.main_view.preview_text = None;
                cx.notify();
            }

            // PDF files - progressive background rendering: Stage 1 (Page 1 immediate), Stage 2 (batches of 3)
            "pdf" => {
                self.state.main_view.preview_text = None;
                let mut init_pdf = crate::ui::views::main_view::PdfPreviewInfo::default();
                init_pdf.current_page = 1;
                init_pdf.page_count = 1;
                init_pdf.rendered_page_path = self.state.main_view.icon_paths.get(&path).cloned();
                self.state.main_view.preview_content = PreviewContent::Pdf(init_pdf);

                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let path_bg = path.clone();
                let bg = cx.background_executor().spawn(async move {
                    #[cfg_attr(not(windows), allow(unused_mut))]
                    let mut info = preview_service::extract_pdf_metadata(&path_bg)?;
                    #[cfg(windows)]
                    {
                        let cache_dir = crate::app_state::icons_cache_dir();
                        let key = crate::app_state::disk_cache_key(&path_bg);
                        if let Ok(pages) = preview_service::render_pdf_page_range(
                            &path_bg,
                            &cache_dir,
                            &key,
                            0,
                            1,
                            720,
                        ) {
                            info.pages = pages;
                        }
                    }
                    Ok::<_, anyhow::Error>(info)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        let mut total_pages = 0u32;
                        let mut should_stream = false;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                match res {
                                    Ok(mut info) => {
                                        total_pages = info.page_count;
                                        should_stream = total_pages > 1;
                                        if info.rendered_page_path.is_none()
                                            && let Some(first) = info.pages.first().cloned()
                                        {
                                            info.rendered_page_path = Some(first);
                                        }
                                        this.state.main_view.preview_content =
                                            PreviewContent::Pdf(info);
                                        cx.notify();
                                    }
                                    Err(e) => {
                                        this.state.main_view.preview_text = Some(format!(
                                            "PDF Preview\n\nFailed to read PDF metadata: {}",
                                            e
                                        ));
                                        cx.notify();
                                    }
                                }
                            })
                            .ok();

                        #[cfg(windows)]
                        if should_stream {
                            let target_end = total_pages.min(20) as i32;
                            let mut next_start = 1i32;
                            let cache_dir = crate::app_state::icons_cache_dir();
                            let key = crate::app_state::disk_cache_key(&path_clone);
                            while next_start < target_end {
                                let batch_path = path_clone.clone();
                                let batch_dir = cache_dir.clone();
                                let batch_key = key.clone();
                                let s = next_start;
                                let batch_bg = async_cx.background_executor().spawn(async move {
                                    preview_service::render_pdf_page_range(
                                        &batch_path,
                                        &batch_dir,
                                        &batch_key,
                                        s,
                                        3,
                                        720,
                                    )
                                });
                                let Ok(batch_pages) = batch_bg.await else {
                                    break;
                                };
                                if batch_pages.is_empty() {
                                    break;
                                }
                                let mut keep_going = false;
                                let _ = this_weak.update(&mut async_cx, |this, cx| {
                                    if this.state.main_view.preview_request_id != req_id {
                                        return;
                                    }
                                    if let PreviewContent::Pdf(ref mut pdf_info) =
                                        this.state.main_view.preview_content
                                    {
                                        pdf_info.pages.extend(batch_pages);
                                        keep_going = true;
                                        cx.notify();
                                    }
                                });
                                if !keep_going {
                                    break;
                                }
                                next_start += 3;
                            }
                        }
                    })
                    .detach();
            }

            // HEIC/HEIF photos (iPhone): OS WIC codec, shell thumbnail fallback
            "heic" | "heif" => {
                self.load_rasterized_image_preview(path, req_id, "heic", cx);
            }

            // JPEG XL (.jxl) -> pure-Rust jxl-oxide decoder, shell thumbnail fallback
            "jxl" => {
                self.load_rasterized_image_preview(path, req_id, "jxl", cx);
            }

            // Camera RAW -> fast embedded JPEG extraction, shell thumbnail fallback
            "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "orf" | "rw2" | "raf" | "pef"
            | "srw" => {
                self.load_rasterized_image_preview(path, req_id, "raw", cx);
            }

            // Exotic/proprietary rasters: OS shell thumbnail -> PNG cache
            "avif" | "psd" | "ai" | "eps" => {
                self.load_rasterized_image_preview(path, req_id, "shell", cx);
            }

            // Raster & Camera Image files -> Bounded <=1024px VRAM-safe preview + EXIF & header metadata
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "ico" | "cur" | "tiff" | "tif"
            | "tga" | "dds" | "pnm" | "pbm" | "pgm" | "ppm" | "hdr" => {
                let mut init_img = ImagePreviewInfo::default();
                init_img.display_path = self
                    .state
                    .main_view
                    .icon_paths
                    .get(&path)
                    .cloned()
                    .unwrap_or_else(|| path.as_path().to_path_buf());
                init_img.format = ext.to_uppercase();
                self.state.main_view.preview_text = None;
                self.state.main_view.preview_content = PreviewContent::Image(init_img);

                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let thumb_svc = self.state.thumbnail_service.clone();
                let bg = cx.background_executor().spawn(async move {
                    match preview_service::extract_image_preview(&path_clone, &ext_clone) {
                        Ok(mut info) => {
                            // If dimensions are still 0 (e.g. RAW/HEIC/PSD not decoded by `image` crate),
                            // try OS shell thumbnail fallback (`IShellItemImageFactory` on Windows)
                            if info.width == 0 && info.height == 0
                                && let Some(poster) = thumb_svc.extract_and_save_poster_png(
                                    &path_clone,
                                    crate::platform::windows::thumbnail_service::ThumbnailSize::ExtraLarge,
                                ) {
                                    info.display_path = poster;
                                }
                            Ok(info)
                        }
                        Err(e) => Err(e),
                    }
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok(info) = res {
                                    this.state.main_view.preview_content =
                                        PreviewContent::Image(info);
                                    cx.notify();
                                }
                            })
                            .ok();
                    })
                    .detach();
            }

            // Audio files - extract metadata & embedded ID3 APIC cover art on background executor
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "ape" | "alac"
            | "aiff" => {
                self.state.main_view.preview_text = Some("Loading audio metadata...".to_string());
                self.state.main_view.preview_content =
                    PreviewContent::Audio(crate::ui::views::main_view::MediaPreviewInfo::default());
                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let bg = cx.background_executor().spawn(async move {
                    preview_service::extract_audio_metadata(&path_clone, &ext_clone)
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let res = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Ok(info) = res {
                                    let mut content_lines = Vec::new();
                                    if let Some(ref title) = info.title {
                                        content_lines.push(format!("Title: {}", title));
                                    }
                                    if let Some(ref artist) = info.artist {
                                        content_lines.push(format!("Artist: {}", artist));
                                    }
                                    if let Some(ref album) = info.album {
                                        content_lines.push(format!("Album: {}", album));
                                    }
                                    this.state.main_view.preview_text = if content_lines.is_empty() {
                                        None
                                    } else {
                                        Some(content_lines.join("\n"))
                                    };
                                    this.state.main_view.preview_content =
                                        PreviewContent::Audio(info);
                                    cx.notify();
                                }
                            })
                            .ok();
                    })
                    .detach();
            }

            // Video files - native MF playback (+ metadata & poster on background executor)
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "3gp"
            | "flv" | "vob" | "ogv" | "m2ts" => {
                self.state.main_view.preview_text = Some("Loading video stream...".to_string());
                let cached_poster = self.state.main_view.icon_paths.get(&path).cloned();
                let mut init_info = crate::ui::views::main_view::MediaPreviewInfo::default();
                init_info.poster_path = cached_poster.clone();
                self.state.main_view.preview_content = PreviewContent::Video(init_info);
                // Native playback session (dropped on next selection change).
                {
                    use crate::platform::windows::media_player::{MfPlayer, VideoBackend};
                    let muted = self.state.main_view.video_muted;
                    match VideoBackend::selected() {
                        VideoBackend::MediaFoundation => {
                            match MfPlayer::open(path.as_path().to_path_buf(), None) {
                                Ok(p) => {
                                    p.set_muted(muted);
                                    self.state.video_player = Some(p);
                                }
                                Err(e) => {
                                    tracing::warn!("MF player unavailable: {}", e);
                                    self.state.video_player = None;
                                }
                            }
                        }
                        VideoBackend::Ffmpeg => {
                            // Reserved hook: ffmpeg-sidecar pump plugs in here.
                            tracing::warn!(
                                "FFmpeg backend not bundled yet \u{2014} timeline simulation active"
                            );
                            self.state.video_player = None;
                        }
                    }
                }

                let mut async_cx = cx.to_async();
                let this_weak = cx.weak_entity();
                #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                let ext_clone = ext.clone();
                let thumb_svc = self.state.thumbnail_service.clone();
                let bg_path = path_clone.clone();
                let xray_enabled = {
                    let cfg = self.state.settings.read(cx).config();
                    cfg.search_indexing.enabled && cfg.search_indexing.xray_enabled
                };
                let bg = cx.background_executor().spawn(async move {
                    let mut info = preview_service::extract_video_metadata(&bg_path, &ext_clone)
                        .unwrap_or_default();
                    if info.poster_path.is_none() {
                        info.poster_path = cached_poster.or_else(|| {
                            thumb_svc.extract_and_save_poster_png(
                                &bg_path,
                                crate::platform::windows::thumbnail_service::ThumbnailSize::Large,
                            )
                        });
                    }
                    if xray_enabled {
                        let db_path = dirs::data_dir()
                            .unwrap_or_else(|| std::path::PathBuf::from("."))
                            .join("files-rs")
                            .join("semantic.db");
                        if db_path.is_file()
                            && let Ok(db) = crate::core::semantic_db::SemanticDb::open(&db_path)
                            && let Ok(apps) =
                                db.get_xray_appearances_for_path(&bg_path.to_string_lossy())
                        {
                            info.xray_pills = apps
                                .iter()
                                .map(crate::core::xray_indexer::XrayTimelinePill::from_appearance)
                                .collect();
                        }
                    }
                    info
                });
                cx.foreground_executor()
                    .spawn(async move {
                        let info = bg.await;
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                if let Some(ref poster) = info.poster_path {
                                    this.state
                                        .main_view
                                        .icon_paths
                                        .insert(path_clone.clone(), poster.clone());
                                }
                                this.state.main_view.preview_text = info.container_info.clone();
                                this.state.main_view.preview_content = PreviewContent::Video(info);
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
            }

            // Archive files - list contents & compression ratio on background executor
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "tgz" | "tbz2" | "zst" | "jar"
            | "apk" | "whl" | "nupkg" | "vsix" => {
                self.load_archive_preview(path, req_id, cx);
            }

            // Known Binary / Executable / System files -> PE/ELF/WASM Header + Hex Inspector
            // Windows PE binaries: show the real icon/thumbnail, never hex.
            "exe" | "dll" | "sys" | "msi" | "cpl" | "scr" | "com" | "ocx" => {
                self.load_rasterized_image_preview(path, req_id, "shell", cx);
            }
            "so" | "dylib" | "wasm" | "bin" | "iso" | "img"
            | "class" | "pyc" | "pyd" | "o" | "lib" | "a" | "pak" | "dat" => {
                self.load_binary_hex_preview(path, req_id, cx);
            }

            // Shortcut files (.lnk / .url)
            "lnk" | "url" => {
                self.load_text_preview(path, req_id, false, cx);
            }

            // Any other file extension: auto-detect bounded text vs binary Hex Inspector!
            _ => {
                self.load_text_preview(path, req_id, false, cx);
            }
        }
    }

    pub(super) fn load_binary_hex_preview(&mut self, path: FilesPath, req_id: u64, cx: &mut Context<Self>) {
        use crate::storage::preview_service;
        use crate::ui::views::main_view::PreviewContent;

        self.state.main_view.preview_text = Some("Inspecting binary header...".to_string());
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();
        let bg = cx.background_executor().spawn(async move {
            preview_service::extract_binary_hex_preview(&path_clone)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        if let Ok((format_description, arch, hex_lines)) = res {
                            this.state.main_view.preview_text = Some(format_description.clone());
                            this.state.main_view.preview_content = PreviewContent::BinaryHex {
                                format_description,
                                arch,
                                hex_lines,
                            };
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    /// Rasterize HEIC/SVG/exotic images to a PNG cache file on the background
    /// executor, then show it via `PreviewContent::Image`.
    pub(super) fn load_rasterized_image_preview(
        &mut self,
        path: FilesPath,
        req_id: u64,
        kind: &str,
        cx: &mut Context<Self>,
    ) {
        use crate::storage::preview_service;
        use crate::ui::views::main_view::{ImagePreviewInfo, PreviewContent};
        self.state.main_view.preview_text = Some("Rendering image preview...".to_string());
        self.state.main_view.preview_content =
            PreviewContent::Image(ImagePreviewInfo {
                display_path: path.as_path().to_path_buf(),
                ..Default::default()
            });
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();
        let kind_owned = kind.to_string();
        let thumb_svc = self.state.thumbnail_service.clone();
        let bg = cx.background_executor().spawn(async move {
            let cache_dir = crate::app_state::icons_cache_dir();
            let out_path = cache_dir.join(format!(
                "{}_{}.png",
                crate::app_state::disk_cache_key(&path_clone),
                kind_owned
            ));
            let fmt_label = path_clone
                .as_path()
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_uppercase())
                .unwrap_or_else(|| kind_owned.to_ascii_uppercase());
            if out_path.exists() {
                return Some((out_path, 0u32, 0u32, fmt_label));
            }
            let decoded_dims: Option<(u32, u32)> = match kind_owned.as_str() {
                "heic" => {
                    #[cfg(windows)]
                    {
                        preview_service::decode_heic_wic_preview(&path_clone, &out_path)
                            .ok()
                            .map(|_| (0, 0))
                    }
                    #[cfg(not(windows))]
                    {
                        None
                    }
                }
                "jxl" => preview_service::decode_jxl_preview(&path_clone, &out_path).ok(),
                "raw" => preview_service::extract_raw_embedded_jpeg(&path_clone, &out_path).ok(),
                _ => None,
            };
            if let Some((w, h)) = decoded_dims {
                return Some((out_path, w, h, fmt_label));
            }
            if out_path.exists() {
                return Some((out_path, 0, 0, fmt_label));
            }
            // Universal fallback: OS shell thumbnail -> PNG cache.
            if let Ok(res) = thumb_svc.extract_thumbnail(
                &path_clone,
                crate::platform::windows::thumbnail_service::ThumbnailSize::Large,
            )
                && !res.data.is_empty()
                    && preview_service::save_bgra_png(&res.data, res.width, res.height, &out_path)
                {
                    return Some((out_path, res.width, res.height, fmt_label));
                }
            None
        });
        cx.foreground_executor()
            .spawn(async move {
                let png = bg.await;
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        this.state.main_view.preview_text = None;
                        this.state.main_view.preview_content = match png {
                            Some((cached, w, h, fmt)) => {
                                let megapixels = (w as f32 * h as f32) / 1_000_000.0;
                                PreviewContent::Image(ImagePreviewInfo {
                                    display_path: cached,
                                    width: w,
                                    height: h,
                                    format: fmt,
                                    megapixels,
                                    ..Default::default()
                                })
                            }
                            // Total failure: generic file card instead of a blank canvas.
                            None => PreviewContent::None,
                        };
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    /// Progressively expand the active text/code preview (`+256 KB`, or up to `4 MB` for `full = true`).
    /// Seek the active preview video player to an exact millisecond timestamp (used by X-Ray pills).
    pub fn seek_preview_video_ms(&mut self, start_ms: i64, cx: &mut Context<Self>) {
        let dur_secs = match &self.state.main_view.preview_content {
            crate::ui::views::types::PreviewContent::Video(info) => info.duration_secs.unwrap_or(0.0),
            _ => 0.0,
        };
        let dur_secs = if dur_secs > 0.0 {
            dur_secs
        } else if let Some(ref p) = self.state.video_player {
            p.duration_secs()
        } else {
            0.0
        };
        if dur_secs > 0.0 {
            let frac = ((start_ms.max(0) as f64) / 1000.0 / dur_secs).clamp(0.0, 1.0) as f32;
            self.state.main_view.video_progress = frac;
            if let Some(ref p) = self.state.video_player {
                p.seek(frac);
            }
            cx.notify();
        }
    }

    pub fn load_more_text_preview(&mut self, full: bool, cx: &mut Context<Self>) {
        use crate::storage::preview_service::{
            MAX_PROGRESSIVE_PREVIEW_BYTES, PROGRESSIVE_STEP_BYTES,
        };
        let next_limit = if full {
            MAX_PROGRESSIVE_PREVIEW_BYTES
        } else {
            (self.state.main_view.preview_byte_limit + PROGRESSIVE_STEP_BYTES)
                .min(MAX_PROGRESSIVE_PREVIEW_BYTES)
        };
        self.state.main_view.preview_byte_limit = next_limit;
        let path = self
            .state
            .active_view()
            .selected_indices
            .iter()
            .next()
            .and_then(|&i| self.state.active_view().items.get(i))
            .map(|it| it.path.clone());
        if let Some(p) = path {
            let req_id = self.state.main_view.preview_request_id;
            let prehighlight = !self.state.main_view.preview_highlighted_lines.is_empty();
            self.load_text_preview_with_limit(p, req_id, prehighlight, next_limit, cx);
        }
    }

    /// Progressively render the next 10 pages of the active PDF preview off the UI thread.
    pub fn load_more_pdf_pages(&mut self, cx: &mut Context<Self>) {
        let (path, start_page, total_pages) = match &self.state.main_view.preview_content {
            crate::ui::views::main_view::PreviewContent::Pdf(info) => {
                let total = info.page_count.max(info.pages.len() as u32);
                let start = info.pages.len() as u32;
                if start >= total {
                    return;
                }
                let p = self
                    .state
                    .active_view()
                    .selected_indices
                    .iter()
                    .next()
                    .and_then(|&i| self.state.active_view().items.get(i))
                    .map(|it| it.path.clone());
                match p {
                    Some(p) => (p, start, total),
                    None => return,
                }
            }
            _ => return,
        };
        let req_id = self.state.main_view.preview_request_id;
        let max_pages = (total_pages.saturating_sub(start_page)).min(10) as i32;
        if max_pages <= 0 {
            return;
        }
        let out_dir = crate::app_state::icons_cache_dir();
        let cache_key = crate::app_state::disk_cache_key(&path);
        let this_weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            crate::storage::preview_service::render_pdf_page_range(
                &path,
                &out_dir,
                &cache_key,
                start_page as i32,
                max_pages,
                800,
            )
            .unwrap_or_default()
        });
        cx.foreground_executor()
            .spawn(async move {
                let more = bg.await;
                let _ = this_weak.update(&mut async_cx, |this, cx| {
                    if this.state.main_view.preview_request_id != req_id || more.is_empty() {
                        return;
                    }
                    if let crate::ui::views::main_view::PreviewContent::Pdf(ref mut info) =
                        this.state.main_view.preview_content
                    {
                        for p in more {
                            let aspect = image::image_dimensions(&p)
                                .map(|(w, h)| (h as f32 / w.max(1) as f32).clamp(0.4, 2.5))
                                .unwrap_or(1.414);
                            info.pages.push(p);
                            info.page_aspects.push(aspect);
                        }
                        info.loaded_pages = info.pages.len() as u32;
                    }
                    cx.notify();
                });
            })
            .detach();
    }

    pub(super) fn load_text_preview(
        &mut self,
        path: FilesPath,
        req_id: u64,
        prehighlight_code: bool,
        cx: &mut Context<Self>,
    ) {
        let initial = crate::storage::preview_service::INITIAL_PREVIEW_READ_BYTES;
        self.state.main_view.preview_byte_limit = initial;
        self.state.main_view.preview_total_bytes = 0;
        self.state.main_view.preview_truncated = false;
        self.load_text_preview_with_limit(path, req_id, prehighlight_code, initial, cx);
    }

    fn load_text_preview_with_limit(
        &mut self,
        path: FilesPath,
        req_id: u64,
        prehighlight_code: bool,
        byte_limit: u64,
        cx: &mut Context<Self>,
    ) {
        use crate::storage::preview_service;
        use crate::ui::views::main_view::{MainView, PreviewContent};

        self.state.main_view.preview_text = Some("Loading preview...".to_string());

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();
        let max_lines = if byte_limit >= 1024 * 1024 {
            4000
        } else if byte_limit >= 512 * 1024 {
            1800
        } else {
            600
        };
        let bg = cx.background_executor().spawn(async move {
            let loaded = preview_service::read_text_with_limit(&path_clone, byte_limit)?;
            match loaded {
                Ok((text, total_bytes, truncated)) => {
                    let highlighted = if prehighlight_code {
                        let capped: String = text
                            .lines()
                            .take(max_lines)
                            .map(|l| {
                                if l.len() > 240 {
                                    let cut = l.char_indices().nth(240).map(|(i, _)| i).unwrap_or(l.len());
                                    format!("{} \u{2026}", &l[..cut])
                                } else {
                                    l.to_string()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        std::sync::Arc::new(MainView::highlight_code(&capped))
                    } else {
                        std::sync::Arc::new(Vec::new())
                    };
                    Ok::<_, anyhow::Error>(Ok((text, highlighted, total_bytes, truncated)))
                }
                Err(binary_sample) => {
                    let (desc, arch) = preview_service::extract_binary_hex_preview(&path_clone)
                        .map(|(d, a, _)| (d, a))
                        .unwrap_or_else(|_| ("Binary File".to_string(), None));
                    let hex_lines = preview_service::format_hex_lines(&binary_sample);
                    Ok(Err((desc, arch, hex_lines)))
                }
            }
        });

        cx.foreground_executor()
            .spawn(async move {
                let result = bg.await;
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        match result {
                            Ok(Ok((text, highlighted, total_bytes, truncated))) => {
                                this.state.main_view.preview_highlighted_lines = highlighted;
                                this.state.main_view.preview_text = Some(text);
                                this.state.main_view.preview_total_bytes = total_bytes;
                                this.state.main_view.preview_truncated = truncated;
                            }
                            Ok(Err((format_description, arch, hex_lines))) => {
                                this.state.main_view.preview_text =
                                    Some(format_description.clone());
                                this.state.main_view.preview_total_bytes = 0;
                                this.state.main_view.preview_truncated = false;
                                this.state.main_view.preview_content = PreviewContent::BinaryHex {
                                    format_description,
                                    arch,
                                    hex_lines,
                                };
                            }
                            Err(_) => {
                                this.state.main_view.preview_text =
                                    Some("Unable to load file preview.".to_string());
                                this.state.main_view.preview_truncated = false;
                            }
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    pub(super) fn load_archive_preview(&mut self, path: FilesPath, req_id: u64, cx: &mut Context<Self>) {
        use crate::storage::archive_service::ArchiveService;
        use crate::storage::preview_service;
        use crate::ui::views::main_view::{ArchivePreviewInfo, PreviewContent};

        self.state.main_view.preview_content =
            PreviewContent::Archive(ArchivePreviewInfo::default());
        self.state.main_view.preview_text = Some("Loading archive contents...".to_string());

        let ext = path
            .as_path()
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();
        let bg = cx.background_executor().spawn(async move {
            if let Ok(info) = preview_service::extract_archive_preview(&path_clone, &ext) {
                return Ok(info);
            }
            let entries = ArchiveService::list_contents(&path_clone)?;
            let entry_count = entries.len();
            let display_entries: Vec<String> = entries.into_iter().take(120).collect();
            Ok::<ArchivePreviewInfo, anyhow::Error>(ArchivePreviewInfo {
                entry_count,
                entries: display_entries,
                uncompressed_size: None,
                compression_ratio: None,
            })
        });
        cx.foreground_executor()
            .spawn(async move {
                match bg.await {
                    Ok(info) => {
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                let content = if info.entry_count > info.entries.len() {
                                    format!(
                                        "Archive Contents ({})\n\n{}\n\n... and {} more entries",
                                        info.entry_count,
                                        info.entries.join("\n"),
                                        info.entry_count - info.entries.len()
                                    )
                                } else {
                                    format!(
                                        "Archive Contents ({})\n\n{}",
                                        info.entry_count,
                                        info.entries.join("\n")
                                    )
                                };
                                this.state.main_view.preview_text = Some(content);
                                this.state.main_view.preview_content =
                                    PreviewContent::Archive(info);
                                cx.notify();
                            })
                            .ok();
                    }
                    Err(e) => {
                        this_weak
                            .update(&mut async_cx, |this, cx| {
                                if this.state.main_view.preview_request_id != req_id {
                                    return;
                                }
                                this.state.main_view.preview_text = Some(format!(
                                    "Archive Preview\n\nUnable to list archive contents:\n{}",
                                    e
                                ));
                                cx.notify();
                            })
                            .ok();
                    }
                }
            })
            .detach();
    }
    pub fn check_third_party_preview_handler(
        &self,
    ) -> crate::ui::views::main_view::ThirdPartyHandler {
        use crate::ui::views::main_view::ThirdPartyHandler;
        use std::process::Command;
        use std::sync::OnceLock;

        static CACHED_HANDLER: OnceLock<ThirdPartyHandler> = OnceLock::new();
        *CACHED_HANDLER
            .get_or_init(|| {
                let probe = |bin: &str, arg: &str| -> bool {
                    let mut cmd = Command::new(bin);
                    cmd.arg(arg);
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x0800_0000);
                    }
                    cmd.output().is_ok()
                };
                if probe("peek.exe", "--version") {
                    return ThirdPartyHandler::Peek;
                }
                if probe("quicklook.exe", "-v") {
                    return ThirdPartyHandler::QuickLook;
                }
                if probe("seer.exe", "--version") {
                    return ThirdPartyHandler::SeerPro;
                }
                ThirdPartyHandler::None
            })
    }

    /// Invoke third-party preview for the currently selected file.
    /// Opens PowerToys Peek, QuickLook, or SeerPro to preview the file.
    pub fn invoke_third_party_preview(&mut self, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::{
            PreviewContent, ThirdPartyHandler, ThirdPartyPreviewInfo,
        };
        use std::process::Command;

        // Get the selected file path
        let selected_path = {
            if let Some(&idx) = self.state.main_view.selected_indices.iter().next() {
                self.state
                    .main_view
                    .items
                    .get(idx)
                    .map(|item| item.path.clone())
            } else {
                None
            }
        };

        let path = match selected_path {
            Some(p) => p,
            None => {
                tracing::debug!("No file selected for third-party preview");
                return;
            }
        };

        let path_str = path.as_path().to_string_lossy().to_string();
        let handler = self.check_third_party_preview_handler();

        // Update preview content state
        self.state.main_view.preview_content = PreviewContent::ThirdParty(ThirdPartyPreviewInfo {
            handler,
            is_available: handler != ThirdPartyHandler::None,
        });

        match handler {
            ThirdPartyHandler::Peek => {
                // PowerToys Peek
                match Command::new("peek.exe")
                    .arg(&path_str)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                {
                    Ok(_) => {
                        tracing::info!("Invoked PowerToys Peek for: {}", path_str);
                    }
                    Err(e) => {
                        tracing::error!("Failed to invoke Peek: {}", e);
                        self.state.main_view.preview_text = Some(format!(
                            "PowerToys Peek is not available or failed to start.\n\nError: {}",
                            e
                        ));
                    }
                }
            }
            ThirdPartyHandler::QuickLook => {
                // QuickLook (Windows)
                match Command::new("quicklook.exe")
                    .arg(&path_str)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                {
                    Ok(_) => {
                        tracing::info!("Invoked QuickLook for: {}", path_str);
                    }
                    Err(e) => {
                        tracing::error!("Failed to invoke QuickLook: {}", e);
                        self.state.main_view.preview_text = Some(format!(
                            "QuickLook is not available or failed to start.\n\nError: {}",
                            e
                        ));
                    }
                }
            }
            ThirdPartyHandler::SeerPro => {
                // SeerPro
                match Command::new("seer.exe")
                    .arg(&path_str)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                {
                    Ok(_) => {
                        tracing::info!("Invoked SeerPro for: {}", path_str);
                    }
                    Err(e) => {
                        tracing::error!("Failed to invoke SeerPro: {}", e);
                        self.state.main_view.preview_text = Some(format!(
                            "SeerPro is not available or failed to start.\n\nError: {}",
                            e
                        ));
                    }
                }
            }
            ThirdPartyHandler::None => {
                // Fall back to built-in shell preview for text-based files
                let ext = path
                    .as_path()
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase();

                match ext.as_str() {
                    "txt" | "md" | "markdown" | "csv" | "json" | "xml" | "rtf" | "log" | "html"
                    | "htm" => {
                        // Load text preview using the shell preview service
                        self.state.main_view.preview_text =
                            Some("Loading shell preview...".to_string());
                        let mut async_cx = cx.to_async();
                        let this_weak = cx.weak_entity();
                        #[cfg_attr(not(windows), allow(unused_variables))]
                let path_clone = path.clone();
                        cx.foreground_executor()
                            .spawn(async move {
                                let service = crate::platform::windows::shell_preview_service::ShellPreviewService::new();
                                let result = service.get_preview_via_shell(&path_clone).await;
                                this_weak
                                    .update(&mut async_cx, |this, cx| {
                                        match result {
                                            Ok(text) => {
                                                let preview = if text.len() > 10000 {
                                                    let truncate_at = text
                                                        .char_indices()
                                                        .nth(10000)
                                                        .map(|(i, _)| i)
                                                        .unwrap_or(text.len());
                                                    format!("{}\n\n[Preview truncated at 10,000 characters]", &text[..truncate_at])
                                                } else {
                                                    text
                                                };
                                                this.state.main_view.preview_text = Some(preview);
                                            }
                                            Err(e) => {
                                                this.state.main_view.preview_text = Some(
                                                    format!("Shell Preview Error\n\n{}", e)
                                                );
                                            }
                                        }
                                        cx.notify();
                                    })
                                    .ok();
                            })
                            .detach();
                    }
                    "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" => {
                        // Log that shell preview would be used
                        tracing::info!(
                            "Shell preview (IPreviewHandler) would be used for .{} file: {}",
                            ext,
                            path_str
                        );
                        self.state.main_view.preview_text = Some(
                            format!(
                                "Shell Preview (IPreviewHandler)\n\nFile type: .{}\n\nThe Windows IPreviewHandler COM interface would render this file, but the implementation is in progress.\n\nThis message will be replaced with the actual preview once the COM interop is complete.",
                                ext
                            )
                        );
                    }
                    _ => {
                        self.state.main_view.preview_text = Some(
                            "Third-Party Preview\n\nNo preview handler detected.\n\nInstall one of:\n  - PowerToys Peek (Microsoft PowerToys)\n  - QuickLook (for Windows)\n  - SeerPro\n\nto enable Spacebar preview.".to_string()
                        );
                    }
                }
            }
        }

        cx.notify();
    }

    pub(crate) fn load_folder_preview(&mut self, path: FilesPath, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::{FolderPreviewItem, PreviewContent};

        self.state.main_view.preview_request_id =
            self.state.main_view.preview_request_id.wrapping_add(1);
        let req_id = self.state.main_view.preview_request_id;
        self.state.main_view.side_pane_bouncy_scroll.set_immediate_offset(0.0);
        self.state
            .main_view
            .side_pane_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));
        self.state.main_view.peek_bouncy_scroll.set_immediate_offset(0.0);
        self.state
            .main_view
            .peek_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let path_clone = path.clone();

        let bg = cx.background_executor().spawn(async move {
            let mut items = Vec::new();
            let mut subfolders = 0usize;
            let mut files = 0usize;
            let mut total_size = 0u64;

            if let Ok(entries) = std::fs::read_dir(path_clone.as_path()) {
                for entry in entries.filter_map(|e| e.ok()).take(200) {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let meta = entry.metadata().ok();
                    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    let size = if is_dir {
                        0
                    } else {
                        meta.as_ref().map(|m| m.len()).unwrap_or(0)
                    };
                    if is_dir {
                        subfolders += 1;
                    } else {
                        files += 1;
                        total_size += size;
                    }
                    if items.len() < 64 {
                        let modified = meta
                            .and_then(|m| m.modified().ok())
                            .map(|st| {
                                let dt: chrono::DateTime<chrono::Local> = st.into();
                                dt.format("%Y-%m-%d %H:%M").to_string()
                            });
                        let ext = if is_dir {
                            "Folder".to_string()
                        } else {
                            entry
                                .path()
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(|s| s.to_uppercase())
                                .unwrap_or_else(|| "File".to_string())
                        };
                        items.push(FolderPreviewItem {
                            name,
                            is_dir,
                            path: FilesPath::from(entry.path()),
                            size,
                            modified,
                            ext,
                        });
                    }
                }
            }
            items.sort_by(|a, b| {
                b.is_dir
                    .cmp(&a.is_dir)
                    .then_with(|| crate::ui::views::helpers::natural_cmp(&a.name, &b.name))
            });
            let recursive_total = crate::storage::folder_size::cached_size(path_clone.as_path())
                .unwrap_or_else(|| {
                    crate::storage::folder_size::compute_and_store(path_clone.as_path())
                });
            let usage_top: Vec<crate::core::disk_usage::TreemapNode> =
                crate::core::disk_usage::collect_directory_usage(path_clone.as_path())
                    .into_iter()
                    .take(6)
                    .collect();
            (
                items,
                subfolders,
                files,
                recursive_total.max(total_size),
                usage_top,
            )
        });

        cx.foreground_executor()
            .spawn(async move {
                let (items, subfolders, files, total_size, usage_top) = bg.await;
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if this.state.main_view.preview_request_id != req_id {
                            return;
                        }
                        this.state.main_view.details_cache.folder_subfolders = subfolders;
                        this.state.main_view.details_cache.folder_files = files;
                        this.state.main_view.details_cache.folder_total_size = total_size;
                        this.state.main_view.folder_usage_top = usage_top;
                        this.state.main_view.preview_content = PreviewContent::Folder(items);
                        this.state.main_view.preview_text = Some(format!(
                            "{} folders, {} files",
                            subfolders, files
                        ));
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    /// Run OCR text extraction on the currently previewed image off-thread.
    pub fn run_preview_image_ocr(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        use crate::ui::views::main_view::PreviewContent;
        if let PreviewContent::Image(ref mut info) = self.state.main_view.preview_content {
            info.ocr_loading = true;
            info.ocr_error = None;
            cx.notify();
        } else {
            return;
        }
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            crate::platform::ocr_service::recognize_image_text(&path)
        });
        cx.foreground_executor()
            .spawn(async move {
                let res = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    if let PreviewContent::Image(ref mut info) = this.state.main_view.preview_content {
                        info.ocr_loading = false;
                        match res {
                            Ok(text) if !text.trim().is_empty() => {
                                info.ocr_text = Some(text);
                                info.ocr_error = None;
                            }
                            Ok(_) => {
                                info.ocr_text = None;
                                info.ocr_error = Some("No text detected in image.".to_string());
                            }
                            Err(e) => {
                                info.ocr_text = None;
                                info.ocr_error = Some(e.to_string());
                            }
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
    }
}
