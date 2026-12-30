import AppKit
import AVFoundation
import LiveKit

struct AudioRoutes {
    weak var owner: AnyObject?
    private(set) var input: String?
    private(set) var output: String?

    mutating func restore(after call: AnyObject, apply: (Bool, String?) -> Void) {
        guard owner === call else { return }
        owner = nil
        refresh(inputs: [], outputs: [], apply: apply)
    }

    mutating func select(input: Bool, id: String?, apply: (Bool, String?) -> Void) {
        if input { self.input = id } else { output = id }
        apply(input, id)
    }

    mutating func refresh(inputs: [String], outputs: [String], apply: (Bool, String?) -> Void) {
        if let input, !inputs.contains(input) { select(input: true, id: nil, apply: apply) }
        if let output, !outputs.contains(output) { select(input: false, id: nil, apply: apply) }
    }
}

@MainActor
final class Devices: NSObject {
    private let manager = AudioManager.shared
    private static var routes = AudioRoutes()
    private var listening = false
    private let labels: CallWindow.Labels
    private let selectCamera: (AVCaptureDevice) -> Void
    private var camera: CameraCapturer?
    let button = NSButton()

    init(_ labels: CallWindow.Labels, selectCamera: @escaping (AVCaptureDevice) -> Void) {
        self.labels = labels
        self.selectCamera = selectCamera
        super.init()
        button.image = NSImage(systemSymbolName: "slider.horizontal.3", accessibilityDescription: nil)
        button.bezelStyle = .rounded
        button.controlSize = .large
        button.toolTip = labels.devices
        button.setAccessibilityLabel(labels.devices)
        button.target = self
        button.action = #selector(show)
        button.isEnabled = false
    }

    func start() {
        guard !listening, !manager.isManualRenderingMode else { return }
        Self.routes.owner = self
        listening = true
        button.isEnabled = true
        manager.onDeviceUpdate = { [weak self] _ in
            Task { @MainActor in self?.refresh() }
        }
    }

    func stop() {
        guard listening else { return }
        listening = false
        if Self.routes.owner === self { manager.onDeviceUpdate = nil }
        button.isEnabled = false
        camera = nil
    }

    func disconnected() {
        Self.routes.restore(after: self, apply: apply)
    }

    func updateCamera(_ capturer: CameraCapturer?) {
        camera = capturer
    }

    private func refresh() {
        guard listening else { return }
        Self.routes.refresh(inputs: manager.inputDevices.map(\.deviceId),
                       outputs: manager.outputDevices.map(\.deviceId), apply: apply)
    }

    private func apply(input: Bool, id: String?) {
        if input {
            manager.inputDevice = manager.inputDevices.first { $0.deviceId == id } ?? manager.defaultInputDevice
        } else {
            manager.outputDevice = manager.outputDevices.first { $0.deviceId == id } ?? manager.defaultOutputDevice
        }
    }

    @objc private func show() {
        guard listening else { return }
        guard let camera else { return showMenu([]) }
        Task { [weak self] in
            let list = try? await CameraCapturer.captureDevices()
            guard let self, listening, self.camera === camera else { return }
            showMenu(list ?? [])
        }
    }

    private func showMenu(_ cameras: [AVCaptureDevice]) {
        refresh()
        let menu = NSMenu()
        func add(_ name: String, _ selected: Bool, _ tag: Int, _ value: Any?) {
            let item = menu.addItem(withTitle: name, action: #selector(choose), keyEquivalent: "")
            item.target = self
            item.tag = tag
            item.representedObject = value
            item.state = selected ? .on : .off
        }
        for input in [true, false] {
            if !input { menu.addItem(.separator()) }
            menu.addItem(withTitle: input ? labels.microphone : labels.output, action: nil, keyEquivalent: "")
            let selected = input ? Self.routes.input : Self.routes.output
            let tag = input ? 1 : 2
            add(labels.system, selected == nil, tag, nil)
            for device in (input ? manager.inputDevices : manager.outputDevices) where !device.isDefault {
                add(device.name, device.deviceId == selected, tag, device.deviceId)
            }
        }
        if let camera, !cameras.isEmpty {
            menu.addItem(.separator())
            menu.addItem(withTitle: labels.camera, action: nil, keyEquivalent: "")
            for device in cameras where device.isConnected {
                add(device.localizedName, camera.device?.uniqueID == device.uniqueID, 3, device)
            }
        }
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.height), in: button)
    }

    @objc private func choose(_ item: NSMenuItem) {
        guard listening else { return }
        if let device = item.representedObject as? AVCaptureDevice {
            if camera != nil, device.isConnected { selectCamera(device) }
        } else {
            Self.routes.select(input: item.tag == 1, id: item.representedObject as? String, apply: apply)
            refresh()
        }
    }
}
