// SiliconFan taskbar widget, like the Mac menu bar: a flat bar before each of CPU temperature,
// fan and system power, fed once a second by the
// daemon's read-only D-Bus Snapshot. Read-only: fan control stays in the app and the tray.
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.plasma5support as P5Support
import org.kde.plasma.workspace.dbus as DBus
import org.kde.kirigami as Kirigami
import "levels.mjs" as Levels

PlasmoidItem {
    id: root

    property var snap: ({})
    property bool up: false
    readonly property var temp: snap.cpu_die !== undefined ? snap.cpu_die : snap.temp_max
    readonly property string tempLabel: snap.cpu_die !== undefined ? "CPU" : "Hottest"

    function poll() {
        const reply = DBus.SystemBus.asyncCall({
            service: "io.github.mocodesheavy.SiliconFan1",
            path: "/io/github/mocodesheavy/SiliconFan1",
            iface: "io.github.mocodesheavy.SiliconFan1",
            member: "Snapshot",
            arguments: [],
            signature: ""
        });
        reply.finished.connect(() => {
            if (reply.isError || !reply.value) {
                root.up = false;
            } else {
                root.snap = reply.value;
                root.up = true;
            }
        });
    }

    Timer {
        interval: 1000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.poll()
    }

    P5Support.DataSource {
        id: exec
        engine: "executable"
        onNewData: (source) => disconnectSource(source)
    }

    preferredRepresentation: compactRepresentation
    toolTipMainText: "SiliconFan"
    toolTipSubText: {
        if (!up) return "Service not running";
        const l = [];
        if (snap.fan_rpm !== undefined) l.push("Fan " + Levels.group(snap.fan_rpm) + " rpm");
        if (temp !== undefined) l.push(tempLabel + " " + Math.round(temp) + " °C");
        if (snap.power_system !== undefined) l.push("System " + Number(snap.power_system).toFixed(1) + " W");
        l.push(snap.controlling ? "SiliconFan in control" : "Apple in control");
        return l.join("\n");
    }

    compactRepresentation: bars
    fullRepresentation: bars // on the desktop (or plasmawindowed) the same bars, just bigger

    Component {
        id: bars
        MouseArea {
            id: compact
            readonly property bool vertical: Plasmoid.formFactor === PlasmaCore.Types.Vertical
            // A vertical or very thin panel has no room for the numbers: bars only.
            readonly property bool showText: !vertical && height >= Kirigami.Units.gridUnit * 1.2
            Layout.minimumWidth: row.implicitWidth
            Layout.preferredWidth: row.implicitWidth
            onClicked: exec.connectSource(Levels.launchCommand()) // the running app comes forward (single instance)

            RowLayout {
                id: row
                height: parent.height
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: compact.showText ? 8 : 3

                Repeater { // like the Mac menu bar: "▎47° ▎3 980 rpm ▎6.4 W"
                    model: Levels.items(root.snap, root.up)
                    delegate: RowLayout {
                        required property var modelData
                        Layout.fillHeight: true
                        spacing: 3
                        Rectangle { // the track
                            Layout.preferredWidth: 4
                            Layout.fillHeight: !compact.showText
                            Layout.preferredHeight: compact.showText ? Math.min(compact.height - 8, 15) : -1
                            Layout.alignment: Qt.AlignVCenter
                            Layout.topMargin: compact.showText ? 0 : 4
                            Layout.bottomMargin: compact.showText ? 0 : 4
                            radius: 2
                            color: Qt.rgba(1, 1, 1, 0.2)
                            Rectangle { // the level, flat colour
                                anchors.bottom: parent.bottom
                                width: parent.width
                                height: Math.max(2, parent.height * modelData.f)
                                radius: 2
                                visible: root.up
                                color: modelData.c
                            }
                        }
                        PlasmaComponents.Label {
                            visible: compact.showText
                            text: modelData.text
                            color: root.up ? Kirigami.Theme.textColor : Kirigami.Theme.disabledTextColor
                        }
                    }
                }
            }
        }
    }
}
