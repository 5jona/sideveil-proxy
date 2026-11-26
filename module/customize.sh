#!/system/bin/sh
#
# Module installation and permission setup script for SideVeil Proxy.
# Executed by KernelSU / APatch / Magisk module installer.
#

SKIPUNZIP=0

ui_print "- Installing SideVeil Proxy module..."

if [ "$ARCH" != "arm64" ]; then
    abort "! Unsupported architecture: $ARCH. SideVeil Proxy requires arm64."
fi

ui_print "- Configuring file permissions..."
set_perm "$MODPATH/service.sh" 0 0 0755
set_perm "$MODPATH/uninstall.sh" 0 0 0755
set_perm "$MODPATH/module.prop" 0 0 0644

if [ -f "$MODPATH/bin/sideveil-proxy-daemon" ]; then
    set_perm "$MODPATH/bin/sideveil-proxy-daemon" 0 0 0755
fi

if [ -f "$MODPATH/bin/mihomo" ]; then
    set_perm "$MODPATH/bin/mihomo" 0 0 0755
fi

if [ -d "$MODPATH/geodata" ]; then
    chown -R 0:0 "$MODPATH/geodata"
    chmod 0755 "$MODPATH/geodata"
    find "$MODPATH/geodata" -type f -exec chmod 0644 {} +
fi

if [ -d "$MODPATH/webroot" ]; then
    set_perm_recursive "$MODPATH/webroot" 0 0 0755 0644
fi

PLUGIN_TARGET="/data/system/sideveil/plugins/sideveil.proxy"
DATA_TARGET="/data/system/sideveil/data/sideveil.proxy"

ui_print "- Preparing SideVeil plugin and data directories..."
mkdir -p "$PLUGIN_TARGET" "$DATA_TARGET"
chown 0:0 "$DATA_TARGET"
chmod 0700 "$DATA_TARGET"

if [ -d "$MODPATH/plugin" ]; then
    if [ -d "$MODPATH/plugin/web" ]; then
        rm -rf "$PLUGIN_TARGET/web/assets"
        rm -rf "$PLUGIN_TARGET/web"
    fi
    cp -rf "$MODPATH/plugin"/* "$PLUGIN_TARGET/"
    chown -R 0:1000 "$PLUGIN_TARGET"
    find "$PLUGIN_TARGET" -type d -exec chmod 0755 {} +
    find "$PLUGIN_TARGET" -type f -exec chmod 0644 {} +
    ui_print "- Installed plugin files to ${PLUGIN_TARGET}"
fi

if [ -x /data/adb/modules/sideveil/bin/sideveil-ctl ]; then
    /data/adb/modules/sideveil/bin/sideveil-ctl plugins grant sideveil.proxy --all-pending >/dev/null 2>&1 || true
fi

ui_print "- SideVeil Proxy installation completed successfully."
