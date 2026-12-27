#!/usr/bin/env bash
set -euo pipefail

BIN_NAME="files-gpui"
VERSION="${VERSION:-0.1.0}"
OUT_DIR="${OUT_DIR:-dist}"
APPDIR="${OUT_DIR}/Files.AppDir"
OUT_APPIMAGE="${OUT_DIR}/Files-${VERSION}-x86_64.AppImage"

echo "Building release binary..."
cargo build --release --bin "${BIN_NAME}"

echo "Preparing AppDir at ${APPDIR}..."
rm -rf "${APPDIR}"
mkdir -p "${APPDIR}/usr/bin"
cp "target/release/${BIN_NAME}" "${APPDIR}/usr/bin/${BIN_NAME}"
chmod +x "${APPDIR}/usr/bin/${BIN_NAME}"

cat > "${APPDIR}/files-rs.desktop" <<EOF
[Desktop Entry]
Name=Files
Exec=${BIN_NAME}
Type=Application
Categories=System;FileManager;
EOF

cat > "${APPDIR}/AppRun" <<EOF
#!/usr/bin/env bash
HERE="\$(dirname "\$(readlink -f "\$0")")"
exec "\${HERE}/usr/bin/${BIN_NAME}" "\$@"
EOF
chmod +x "${APPDIR}/AppRun"

if command -v appimagetool >/dev/null 2>&1; then
  appimagetool "${APPDIR}" "${OUT_APPIMAGE}"
  echo "Done: ${OUT_APPIMAGE}"
else
  echo "AppDir ready at ${APPDIR} (install appimagetool to produce ${OUT_APPIMAGE})."
fi
