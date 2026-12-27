#!/usr/bin/env bash
set -euo pipefail

PKG_NAME="files-rs"
BIN_NAME="files-gpui"
VERSION="${VERSION:-0.1.0}"
ARCH="${ARCH:-amd64}"
OUT_DIR="${OUT_DIR:-dist}"
STAGE="${OUT_DIR}/${PKG_NAME}_${VERSION}_${ARCH}"
DEB_PATH="${OUT_DIR}/${PKG_NAME}_${VERSION}_${ARCH}.deb"

echo "Building release binary..."
cargo build --release --bin "${BIN_NAME}"

echo "Staging Debian package at ${STAGE}..."
rm -rf "${STAGE}"
mkdir -p "${STAGE}/DEBIAN" "${STAGE}/usr/bin" "${STAGE}/usr/share/applications"
cp "target/release/${BIN_NAME}" "${STAGE}/usr/bin/${BIN_NAME}"
chmod 755 "${STAGE}/usr/bin/${BIN_NAME}"

cat > "${STAGE}/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Maintainer: files-rs maintainers
Description: Fast GPU-accelerated cross-platform file manager built in Rust and GPUI.
EOF

cat > "${STAGE}/usr/share/applications/${PKG_NAME}.desktop" <<EOF
[Desktop Entry]
Name=Files
Comment=Fast GPU-accelerated file manager
Exec=${BIN_NAME}
Terminal=false
Type=Application
Categories=System;FileManager;
EOF

dpkg-deb --build "${STAGE}" "${DEB_PATH}"
echo "Done: ${DEB_PATH}"
