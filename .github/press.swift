// press <app> <width> <height> <x> <y>: presses a point of what its window shows, which is of that size.
import Cocoa

let arguments = CommandLine.arguments
let numbers = arguments.dropFirst(2).compactMap(Double.init)
let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
let own = windows.filter { $0["kCGWindowOwnerName"] as? String == arguments[1] && $0["kCGWindowLayer"] as? Int == 0 }
let bounds = own.compactMap { CGRect(dictionaryRepresentation: $0["kCGWindowBounds"] as! CFDictionary) }
guard numbers.count == 4, let window = bounds.max(by: { $0.height < $1.height }) else {
    print("no window of \(arguments[1]) among \(Set(windows.compactMap { $0["kCGWindowOwnerName"] as? String }))")
    exit(1)
}
// Its title bar is what is left at the top.
let scale = window.width / numbers[0]
let point = CGPoint(x: window.minX + numbers[2] * scale, y: window.maxY - (numbers[1] - numbers[3]) * scale)
print("\(window) \(point)")
for type in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
    usleep(120_000)
}
