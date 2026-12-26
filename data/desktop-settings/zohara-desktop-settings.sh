# In Cinnamon and Xfce, Zohara Settings stands in for their settings programs: its commands and menu entries of the same names
# come first (docs/EVERY-DESKTOP.md in zohara-settings). Their packages are not changed, and Plasma never gets this.
# To have their own programs: Settings > Personalization, or `touch ~/.config/zohara/keep-desktop-settings`.
_zohara_menu=
case "${XDG_CURRENT_DESKTOP:-${DESKTOP_SESSION:-}}" in
    X-Cinnamon* | *cinnamon*) _zohara_menu=cinnamon ;;
    XFCE* | *xfce*) _zohara_menu=xfce ;;
esac
if [ -n "$_zohara_menu" ] && [ ! -e "${XDG_CONFIG_HOME:-$HOME/.config}/zohara/keep-desktop-settings" ]; then
    case ":$PATH:" in
        *:/usr/lib/zohara/settings-bin:*) ;;
        *)
            PATH="/usr/lib/zohara/settings-bin:$PATH"
            XDG_DATA_DIRS="/usr/share/zohara/desktop-settings/$_zohara_menu:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
            export PATH XDG_DATA_DIRS
            ;;
    esac
fi
unset _zohara_menu
