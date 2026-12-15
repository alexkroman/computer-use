// A window that records every mouse and keyboard event it receives, one JSON
// object per line, so tests/mac_input.rs can check what the Mac backend
// actually delivered. Coordinates are screen points with a top-left origin,
// the same space the backend's `Computer` trait uses.
//
// Usage: EventProbe LOG_PATH

import AppKit

let logPath = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "/tmp/event-probe.jsonl"
FileManager.default.createFile(atPath: logPath, contents: nil)
let logHandle = FileHandle(forWritingAtPath: logPath)!

func log(_ fields: [String: Any]) {
  let data = try! JSONSerialization.data(withJSONObject: fields, options: [.sortedKeys])
  logHandle.write(data)
  logHandle.write("\n".data(using: .utf8)!)
}

// The window's frame and its colour patches, in screen points from the
// top-left corner. tests/mac_input.rs reads them from the "ready" line.
let windowFrame = (x: 100.0, y: 100.0, w: 800.0, h: 500.0)
let patches: [(name: String, color: NSColor, x: Double, y: Double, w: Double, h: Double)] = [
  ("red", NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1), 40, 40, 120, 120),
  ("green", NSColor(srgbRed: 0, green: 1, blue: 0, alpha: 1), 640, 40, 120, 120),
  ("blue", NSColor(srgbRed: 0, green: 0, blue: 1, alpha: 1), 40, 340, 120, 120),
  ("black", NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 1), 640, 340, 120, 120),
]

final class ProbeWindow: NSWindow {
  override var canBecomeKey: Bool { true }
  override var canBecomeMain: Bool { true }
}

final class ProbeView: NSView {
  override var isFlipped: Bool { true }
  override var acceptsFirstResponder: Bool { true }
  override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

  override func draw(_ dirtyRect: NSRect) {
    NSColor.white.setFill()
    bounds.fill()
    for patch in patches {
      patch.color.setFill()
      NSRect(x: patch.x, y: patch.y, width: patch.w, height: patch.h).fill()
    }
  }
}

func modifierNames(_ flags: NSEvent.ModifierFlags) -> [String] {
  var names: [String] = []
  if flags.contains(.command) { names.append("cmd") }
  if flags.contains(.control) { names.append("ctrl") }
  if flags.contains(.option) { names.append("alt") }
  if flags.contains(.shift) { names.append("shift") }
  return names
}

let typeNames: [NSEvent.EventType: String] = [
  .leftMouseDown: "leftDown", .leftMouseUp: "leftUp",
  .rightMouseDown: "rightDown", .rightMouseUp: "rightUp",
  .otherMouseDown: "otherDown", .otherMouseUp: "otherUp",
  .leftMouseDragged: "leftDragged", .scrollWheel: "scroll",
  .keyDown: "keyDown", .flagsChanged: "flags",
]

final class AppDelegate: NSObject, NSApplicationDelegate {
  var window: ProbeWindow!

  func applicationDidFinishLaunching(_ notification: Notification) {
    let screen = NSScreen.screens[0]
    let screenHeight = screen.frame.height
    let frame = NSRect(
      x: windowFrame.x, y: screenHeight - windowFrame.y - windowFrame.h,
      width: windowFrame.w, height: windowFrame.h)
    window = ProbeWindow(
      contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
    window.level = .floating
    window.isOpaque = true
    window.hasShadow = false
    let view = ProbeView(frame: NSRect(x: 0, y: 0, width: windowFrame.w, height: windowFrame.h))
    window.contentView = view
    window.makeKeyAndOrderFront(nil)
    window.makeFirstResponder(view)
    NSApp.activate(ignoringOtherApps: true)

    let mask: NSEvent.EventTypeMask = [
      .leftMouseDown, .leftMouseUp, .rightMouseDown, .rightMouseUp, .otherMouseDown, .otherMouseUp,
      .leftMouseDragged, .scrollWheel, .keyDown, .flagsChanged,
    ]
    NSEvent.addLocalMonitorForEvents(matching: mask) { event in
      var fields: [String: Any] = ["type": typeNames[event.type] ?? "other"]
      // Where the event happened, not where the pointer is by the time it is
      // handled: during a drag the pointer has already moved on.
      var point = NSEvent.mouseLocation
      if let window = event.window, event.type != .keyDown, event.type != .flagsChanged {
        point = window.convertPoint(toScreen: event.locationInWindow)
      }
      fields["x"] = point.x
      fields["y"] = screenHeight - point.y
      fields["mods"] = modifierNames(event.modifierFlags)
      switch event.type {
      case .keyDown:
        fields["chars"] = event.characters ?? ""
        fields["base"] = event.charactersIgnoringModifiers ?? ""
        fields["keyCode"] = Int(event.keyCode)
        fields["repeat"] = event.isARepeat
        log(fields)
        return nil  // swallow: an unhandled key only beeps
      case .flagsChanged:
        fields["keyCode"] = Int(event.keyCode)
      case .scrollWheel:
        fields["dx"] = Double(event.scrollingDeltaX)
        fields["dy"] = Double(event.scrollingDeltaY)
      default:
        fields["clicks"] = event.clickCount
        fields["button"] = event.buttonNumber
      }
      log(fields)
      return event
    }

    // Focus changes explain keys that never arrive.
    for (name, key) in [
      (NSWindow.didBecomeKeyNotification, true), (NSWindow.didResignKeyNotification, false),
    ] {
      NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { _ in
        log(["type": "focus", "key": key, "active": NSApp.isActive])
      }
    }

    // Give the window server a moment to put the window on screen.
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) {
      log([
        "type": "ready",
        "screen": [Double(screen.frame.width), Double(screen.frame.height)],
        "scale": Double(screen.backingScaleFactor),
        "window": [windowFrame.x, windowFrame.y, windowFrame.w, windowFrame.h],
        "patches": patches.map { ["name": $0.name, "x": $0.x, "y": $0.y, "w": $0.w, "h": $0.h] },
        "key": self.window.isKeyWindow,
        "active": NSApp.isActive,
      ])
    }
  }
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
