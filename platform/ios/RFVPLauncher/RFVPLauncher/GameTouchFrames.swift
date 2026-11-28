// The script samples hover and held-button state once per VM frame. UIKit may
// deliver an entire tap between two display callbacks.
struct GameTouchFrames {
    struct Event {
        let phase: Int32
        let x: Double
        let y: Double
    }
    private var events: [Event] = []

    mutating func enqueue(_ phase: Int32, _ x: Double, _ y: Double) {
        let event = Event(phase: phase, x: x, y: y)
        if phase == 3 {
            // Drop unplayed gestures on cancellation; release any delivered press.
            events = [event]
            return
        }
        if phase == 0 {
            events.append(Event(phase: 1, x: x, y: y))
        } else if phase == 1 && events.last?.phase == 1 {
            events.removeLast()
        }
        events.append(event)
    }

    mutating func next() -> Event? {
        events.isEmpty ? nil : events.removeFirst()
    }
}

