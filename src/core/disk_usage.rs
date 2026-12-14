//! Squarified Disk Usage Treemap layout & directory usage collector.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct TreemapNode {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
    pub share: f32,
}

#[derive(Debug, Clone)]
pub struct TreemapRect {
    pub node: TreemapNode,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color_idx: usize,
}

fn worst_aspect_ratio(row_areas: &[f32], side: f32) -> f32 {
    if row_areas.is_empty() || side <= 0.0 {
        return f32::INFINITY;
    }
    let sum: f32 = row_areas.iter().sum();
    if sum <= 0.0 {
        return f32::INFINITY;
    }
    let s2 = sum * sum;
    let side2 = side * side;
    let mut worst = 0.0f32;
    for &a in row_areas {
        if a <= 0.0 {
            continue;
        }
        let r1 = (side2 * a) / s2;
        let r2 = s2 / (side2 * a);
        worst = worst.max(r1.max(r2));
    }
    worst
}

/// Lay out `nodes` into `[0..width, 0..height]` using Bruls–Huizing–van Wijk squarified treemaps.
pub fn layout_squarified(nodes: Vec<TreemapNode>, width: f32, height: f32) -> Vec<TreemapRect> {
    if width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let mut items: Vec<(usize, TreemapNode)> = nodes
        .into_iter()
        .filter(|n| n.size > 0)
        .enumerate()
        .collect();
    if items.is_empty() {
        return Vec::new();
    }
    items.sort_unstable_by_key(|(_, n)| std::cmp::Reverse(n.size));

    let total_bytes: u64 = items.iter().map(|(_, n)| n.size).sum();
    if total_bytes == 0 {
        return Vec::new();
    }
    let total_area = width * height;
    let areas: Vec<f32> = items
        .iter()
        .map(|(_, n)| (n.size as f64 / total_bytes as f64 * total_area as f64) as f32)
        .collect();

    let mut out = Vec::with_capacity(items.len());
    let mut rx = 0.0f32;
    let mut ry = 0.0f32;
    let mut rw = width;
    let mut rh = height;
    let mut idx = 0usize;

    while idx < items.len() {
        let horizontal_row = rw >= rh;
        let side = if horizontal_row { rh } else { rw };
        let mut row_end = idx + 1;
        let mut row_areas = vec![areas[idx]];
        let mut best_worst = worst_aspect_ratio(&row_areas, side);

        while row_end < items.len() {
            row_areas.push(areas[row_end]);
            let cand_worst = worst_aspect_ratio(&row_areas, side);
            if cand_worst <= best_worst {
                best_worst = cand_worst;
                row_end += 1;
            } else {
                row_areas.pop();
                break;
            }
        }

        let row_sum: f32 = row_areas.iter().sum();
        let row_thickness = if side > 0.0 {
            (row_sum / side).min(if horizontal_row { rw } else { rh })
        } else {
            0.0
        };

        let mut cursor = if horizontal_row { ry } else { rx };
        for (offset, area) in row_areas.iter().enumerate() {
            let (orig_idx, node) = items[idx + offset].clone();
            let len = if row_thickness > 0.0 {
                area / row_thickness
            } else {
                0.0
            };
            let (x, y, w, h) = if horizontal_row {
                (rx, cursor, row_thickness, len)
            } else {
                (cursor, ry, len, row_thickness)
            };
            out.push(TreemapRect {
                node,
                x,
                y,
                w: w.max(0.0),
                h: h.max(0.0),
                color_idx: orig_idx,
            });
            cursor += len;
        }

        if horizontal_row {
            rx += row_thickness;
            rw = (rw - row_thickness).max(0.0);
        } else {
            ry += row_thickness;
            rh = (rh - row_thickness).max(0.0);
        }
        idx = row_end;
    }

    out
}

/// Collect immediate children of `dir` with cached/computed sizes and normalized shares.
pub fn collect_directory_usage(dir: &Path) -> Vec<TreemapNode> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut raw: Vec<(String, PathBuf, u64, bool)> = Vec::new();
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = ft.is_dir();
        let size = if is_dir {
            crate::storage::folder_size::peek_cached_size(&path)
                .unwrap_or_else(|| crate::storage::folder_size::compute_and_store(&path))
        } else {
            entry.metadata().map(|m| m.len()).unwrap_or(0)
        };
        if size > 0 {
            raw.push((name, path, size, is_dir));
        }
    }
    let total: u64 = raw.iter().map(|(_, _, s, _)| *s).sum();
    let denom = total.max(1) as f32;
    let mut nodes: Vec<TreemapNode> = raw
        .into_iter()
        .map(|(name, path, size, is_dir)| TreemapNode {
            name,
            path,
            size,
            is_dir,
            share: size as f32 / denom,
        })
        .collect();
    nodes.sort_unstable_by_key(|n| std::cmp::Reverse(n.size));
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_node(name: &str, size: u64) -> TreemapNode {
        TreemapNode {
            name: name.to_string(),
            path: PathBuf::from(name),
            size,
            is_dir: false,
            share: 0.0,
        }
    }

    #[test]
    fn test_layout_squarified_preserves_area_and_bounds() {
        let nodes = vec![
            mk_node("a", 600),
            mk_node("b", 600),
            mk_node("c", 400),
            mk_node("d", 300),
            mk_node("e", 200),
            mk_node("f", 200),
            mk_node("g", 100),
        ];
        let rects = layout_squarified(nodes, 800.0, 600.0);
        assert_eq!(rects.len(), 7);
        let sum_area: f32 = rects.iter().map(|r| r.w * r.h).sum();
        assert!((sum_area - 480_000.0).abs() < 10.0);
        for r in &rects {
            assert!(r.x >= 0.0 && r.y >= 0.0);
            assert!(r.x + r.w <= 800.5);
            assert!(r.y + r.h <= 600.5);
        }
    }

    #[test]
    fn test_layout_squarified_empty_and_zero_sizes() {
        assert!(layout_squarified(Vec::new(), 100.0, 100.0).is_empty());
        assert!(layout_squarified(vec![mk_node("z", 0)], 100.0, 100.0).is_empty());
        assert!(layout_squarified(vec![mk_node("a", 10)], 0.0, 100.0).is_empty());
    }
}
