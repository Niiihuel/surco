// press <app> <width> <height> <x> <y> [<y2>]: presses a point of what its window shows, which is of that size, and
// lets go of it at another height.
import Cocoa

let arguments = CommandLine.arguments
let numbers = arguments.dropFirst(2).compactMap(Double.init)
let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
let own = windows.filter { $0["kCGWindowOwnerName"] as? String == arguments[1] && $0["kCGWindowLayer"] as? Int == 0 }
let bounds = own.compactMap { CGRect(dictionaryRepresentation: $0["kCGWindowBounds"] as! CFDictionary) }
guard [4, 5].contains(numbers.count), let window = bounds.max(by: { $0.height < $1.height }) else {
    print("no window of \(arguments[1]) among \(Set(windows.compactMap { $0["kCGWindowOwnerName"] as? String }))")
    exit(1)
}
// Its title bar is what is left at the top.
let scale = window.width / numbers[0]
func post(_ type: CGEventType, _ y: Double, _ pause: UInt32) {
    let point = CGPoint(x: window.minX + numbers[2] * scale, y: window.maxY - (numbers[1] - y) * scale)
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
    usleep(pause)
}
let start = numbers[3], end = numbers.last!
print("\(window) \(numbers)")
post(.mouseMoved, start, 120_000)
post(.leftMouseDown, start, 120_000)
if end != start {
    for step in 1...30 {
        post(.leftMouseDragged, start + (end - start) * Double(step) / 30, 8_000)
    }
}
post(.leftMouseUp, end, 120_000)
