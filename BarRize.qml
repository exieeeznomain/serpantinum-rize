import QtQuick
import qs.sdk

BarFace {
    id: root
    tooltip: "RIZE"
    padding: s(7)
    Component.onCompleted: {
        if (plugin && plugin.main && !isPreview) plugin.main.bars = plugin.main.bars.concat([root])
    }
    Component.onDestruction: {
        if (plugin && plugin.main) plugin.main.bars = plugin.main.bars.filter(b => b !== root)
    }
    function open(page) {
        if (isPreview || !barWindow) return
        const a = screenAnchorFor(root)
        plugin.main.toggle(a.screen, barWindow.barPosition, a.x, a.y, page)
    }
    onClicked: open("search")
    onRightClicked: open("library")
    onMiddleClicked: open("playing")
    Image {
        width: root.s(24)
        height: width
        source: Qt.resolvedUrl("rize.png")
        mipmap: true
    }
}
