//! The pen and the touch screen on Linux, with Wayland.
//!
//! GPUI asks Wayland for the mouse and the keyboard only. This asks the
//! same connection, as a guest, for the pens (`zwp_tablet_manager_v2`) and
//! the touch screens (`wl_touch`) of the same window. From then on the
//! system no longer makes a mouse of them: [`TabletRouter`] does.
//!
//! **Never wait here.** GPUI reads the connection on this same thread:
//! waiting for an answer could block the app. The questions are sent, and a
//! timer looks at what came for us meanwhile: GPUI's reading puts it in our
//! own queue.

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use gpui::{App, Pixels, Point, Task, Window, point, px};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::protocol::{wl_registry, wl_seat, wl_surface, wl_touch};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1::{self, Shape, WpCursorShapeDeviceV1},
    wp_cursor_shape_manager_v1::{self, WpCursorShapeManagerV1},
};
use wayland_protocols::wp::tablet::zv2::client::{
    zwp_tablet_manager_v2::{self, ZwpTabletManagerV2},
    zwp_tablet_pad_group_v2::{self, ZwpTabletPadGroupV2},
    zwp_tablet_pad_ring_v2::{self, ZwpTabletPadRingV2},
    zwp_tablet_pad_strip_v2::{self, ZwpTabletPadStripV2},
    zwp_tablet_pad_v2::{self, ZwpTabletPadV2},
    zwp_tablet_seat_v2::{self, ZwpTabletSeatV2},
    zwp_tablet_tool_v2::{self, ZwpTabletToolV2},
    zwp_tablet_v2::{self, ZwpTabletV2},
};

use super::router::{PenReport, RoutedInput, TabletReport, TabletRouter};
use super::{PenState, SharedPen, tilt_from_degrees};
use crate::editor::{Redo, Undo};

/// How often what came is looked at: while something touches, and otherwise.
const BUSY_DELAY: Duration = Duration::from_millis(4);
const IDLE_DELAY: Duration = Duration::from_millis(16);

/// The two buttons of a pen, as Linux numbers them (`BTN_STYLUS`,
/// `BTN_STYLUS2`).
const FIRST_BUTTON: u32 = 0x14b;
const SECOND_BUTTON: u32 = 0x14c;

/// The hardest a pen presses.
const FULL_PRESSURE: f32 = 65535.;

/// Listens to the pens and the fingers over `window` and gives it their
/// events, until the task is dropped. `None` without Wayland.
pub(super) fn listen(
    pen: SharedPen,
    finger_grabs: impl Fn(Point<Pixels>, &App) -> bool + 'static,
    window: &Window,
    cx: &App,
) -> Option<Task<()>> {
    let mut guest = Guest::join(window)?;
    let task = window.spawn(cx, async move |cx| {
        let started = Instant::now();
        let mut router = TabletRouter::default();
        loop {
            let is_busy = guest.devices.is_touched();
            let delay = if is_busy { BUSY_DELAY } else { IDLE_DELAY };
            cx.background_executor().timer(delay).await;
            let Some(reports) = guest.take_reports() else {
                // The connection is lost: the app is about to stop.
                return;
            };
            let has_window = cx.update(|window, cx| {
                for mut report in reports {
                    if let TabletReport::FingerDown {
                        position,
                        is_grabbed,
                        ..
                    } = &mut report
                    {
                        *is_grabbed = finger_grabs(*position, cx);
                    }
                    let routed = router.route(report, started.elapsed(), window.modifiers());
                    give(routed, &pen, window, cx);
                }
                give(router.wait(started.elapsed()), &pen, window, cx);
            });
            if has_window.is_err() {
                return;
            }
        }
    });
    Some(task)
}

/// Gives the window its events, one after the other, each with what makes
/// it in `pen`. The mouse's own events, between them, find it empty.
fn give(routed: Vec<RoutedInput>, pen: &SharedPen, window: &mut Window, cx: &mut App) {
    for input in routed {
        match input {
            RoutedInput::Event(state, event) => {
                pen.set(state);
                window.dispatch_event(event, cx);
                pen.set(PenState::default());
            }
            RoutedInput::Undo => window.dispatch_action(Box::new(Undo), cx),
            RoutedInput::Redo => window.dispatch_action(Box::new(Redo), cx),
        }
    }
}

/// Our side of GPUI's connection, with a queue of our own.
struct Guest {
    connection: Connection,
    queue: EventQueue<Devices>,
    devices: Devices,
}

impl Guest {
    /// Joins the connection of `window` and asks for its devices.
    fn join(window: &Window) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) =
            HasDisplayHandle::display_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        let RawWindowHandle::Wayland(surface) =
            HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        // SAFETY: it is the connection GPUI keeps open as long as the app
        // runs. The guest is dropped with its window, before it.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let queue = connection.new_event_queue();
        // Its answers say which devices there are. The connection forgets it
        // with the guest.
        connection.display().get_registry(&queue.handle(), ());
        connection.flush().ok()?;
        Some(Self {
            connection,
            queue,
            devices: Devices::new(surface.surface.as_ptr()),
        })
    }

    /// What came since the last time. `None` when the connection is lost.
    fn take_reports(&mut self) -> Option<Vec<TabletReport>> {
        self.queue.dispatch_pending(&mut self.devices).ok()?;
        // Sends what the events made us ask. A full connection is sent by
        // GPUI, a lost one is seen above.
        let _ = self.connection.flush();
        Some(std::mem::take(&mut self.devices.reports))
    }
}

impl Drop for Guest {
    /// Gives the devices back: the system makes a mouse of them again.
    fn drop(&mut self) {
        self.devices.release();
        let _ = self.connection.flush();
    }
}

/// A pen near a tablet. Its events come one by one, and `Frame` says they
/// are all there.
#[derive(Default)]
struct Pen {
    report: PenReport,
    /// Whether it is near our window.
    is_near: bool,
    /// How far it leans, in degrees, to the right and downwards.
    tilt: Option<(f32, f32)>,
    /// Chooses the shape of its cursor.
    cursor: Option<WpCursorShapeDeviceV1>,
}

/// A seat: one person's devices.
struct Seat {
    seat: wl_seat::WlSeat,
    touch: Option<wl_touch::WlTouch>,
    tablets: Option<ZwpTabletSeatV2>,
}

/// The devices of the connection, and what they reported.
struct Devices {
    /// Our window's surface, only compared with those of the events.
    surface: *mut c_void,
    tablet_manager: Option<ZwpTabletManagerV2>,
    cursor_shapes: Option<WpCursorShapeManagerV1>,
    seats: Vec<Seat>,
    pens: HashMap<ObjectId, (ZwpTabletToolV2, Pen)>,
    /// The fingers that landed on our window.
    fingers: Vec<i32>,
    reports: Vec<TabletReport>,
}

impl Devices {
    fn new(surface: *mut c_void) -> Self {
        Self {
            surface,
            tablet_manager: None,
            cursor_shapes: None,
            seats: Vec::new(),
            pens: HashMap::new(),
            fingers: Vec::new(),
            reports: Vec::new(),
        }
    }

    fn is_our_window(&self, surface: &wl_surface::WlSurface) -> bool {
        surface.id().as_ptr().cast::<c_void>() == self.surface
    }

    /// Whether a pen is near, or a finger touches.
    fn is_touched(&self) -> bool {
        !self.fingers.is_empty() || self.pens.values().any(|(_, pen)| pen.is_near)
    }

    /// Asks for the pens of the seats that don't have them yet: the seats
    /// and the tablet manager come in any order.
    fn ask_for_pens(&mut self, queue: &QueueHandle<Self>) {
        let Some(manager) = &self.tablet_manager else {
            return;
        };
        for seat in &mut self.seats {
            if seat.tablets.is_none() {
                seat.tablets = Some(manager.get_tablet_seat(&seat.seat, queue, ()));
            }
        }
    }

    fn release(&mut self) {
        for (_, (tool, pen)) in self.pens.drain() {
            if let Some(cursor) = pen.cursor {
                cursor.destroy();
            }
            tool.destroy();
        }
        for seat in self.seats.drain(..) {
            if let Some(touch) = seat.touch {
                release_touch(&touch);
            }
            if let Some(tablets) = seat.tablets {
                tablets.destroy();
            }
            if seat.seat.version() >= wl_seat::REQ_RELEASE_SINCE {
                seat.seat.release();
            }
        }
        if let Some(manager) = self.tablet_manager.take() {
            manager.destroy();
        }
        if let Some(shapes) = self.cursor_shapes.take() {
            shapes.destroy();
        }
    }
}

/// Stops listening to a touch screen. Old systems have no way to say it.
fn release_touch(touch: &wl_touch::WlTouch) {
    if touch.version() >= wl_touch::REQ_RELEASE_SINCE {
        touch.release();
    }
}

fn place(x: f64, y: f64) -> Point<Pixels> {
    point(px(x as f32), px(y as f32))
}

// --- The devices there are ----------------------------------------------------------

impl Dispatch<wl_registry::WlRegistry, ()> for Devices {
    fn event(
        devices: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        if interface == wl_seat::WlSeat::interface().name {
            devices.seats.push(Seat {
                seat: registry.bind(name, version.min(5), queue, ()),
                touch: None,
                tablets: None,
            });
        } else if interface == ZwpTabletManagerV2::interface().name {
            devices.tablet_manager = Some(registry.bind(name, 1, queue, ()));
        } else if interface == WpCursorShapeManagerV1::interface().name {
            devices.cursor_shapes = Some(registry.bind(name, 1, queue, ()));
        } else {
            return;
        }
        devices.ask_for_pens(queue);
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Devices {
    fn event(
        devices: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };
        let Some(known) = devices.seats.iter_mut().find(|known| known.seat == *seat) else {
            return;
        };
        let has_touch = capabilities.contains(wl_seat::Capability::Touch);
        if has_touch && known.touch.is_none() {
            known.touch = Some(seat.get_touch(queue, ()));
        } else if !has_touch && let Some(touch) = known.touch.take() {
            release_touch(&touch);
            devices.fingers.clear();
            devices.reports.push(TabletReport::FingersCancelled);
        }
    }
}

impl Dispatch<ZwpTabletSeatV2, ()> for Devices {
    fn event(
        devices: &mut Self,
        _: &ZwpTabletSeatV2,
        event: zwp_tablet_seat_v2::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let zwp_tablet_seat_v2::Event::ToolAdded { id: tool } = event {
            let cursor = devices
                .cursor_shapes
                .as_ref()
                .map(|shapes| shapes.get_tablet_tool_v2(&tool, queue, ()));
            let pen = Pen {
                cursor,
                ..Pen::default()
            };
            devices.pens.insert(tool.id(), (tool, pen));
        }
    }

    event_created_child!(Devices, ZwpTabletSeatV2, [
        zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (ZwpTabletV2, ()),
        zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (ZwpTabletToolV2, ()),
        zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (ZwpTabletPadV2, ()),
    ]);
}

// --- The pen ------------------------------------------------------------------------

impl Dispatch<ZwpTabletToolV2, ()> for Devices {
    fn event(
        devices: &mut Self,
        tool: &ZwpTabletToolV2,
        event: zwp_tablet_tool_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_tablet_tool_v2::{ButtonState, Event, Type};
        let is_our_window = match &event {
            Event::ProximityIn { surface, .. } => devices.is_our_window(surface),
            _ => false,
        };
        let Some((_, pen)) = devices.pens.get_mut(&tool.id()) else {
            return;
        };
        match event {
            Event::Type {
                tool_type: WEnum::Value(Type::Eraser),
            } => pen.report.is_eraser = true,
            Event::ProximityIn { serial, .. } if is_our_window => {
                pen.is_near = true;
                if let Some(cursor) = &pen.cursor {
                    cursor.set_shape(serial, Shape::Crosshair);
                }
            }
            Event::ProximityOut if pen.is_near => {
                pen.is_near = false;
                pen.tilt = None;
                pen.report = PenReport {
                    is_eraser: pen.report.is_eraser,
                    ..PenReport::default()
                };
                devices.reports.push(TabletReport::PenLeft);
            }
            Event::Down { .. } => pen.report.is_down = true,
            Event::Up => pen.report.is_down = false,
            Event::Motion { x, y } => pen.report.position = place(x, y),
            Event::Pressure { pressure } => {
                pen.report.tip.pressure = Some(pressure as f32 / FULL_PRESSURE);
            }
            Event::Tilt { tilt_x, tilt_y } => {
                pen.tilt = Some((tilt_x as f32, tilt_y as f32));
            }
            Event::Button {
                button,
                state: WEnum::Value(state),
                ..
            } => {
                let is_held = state == ButtonState::Pressed;
                match button {
                    FIRST_BUTTON => pen.report.first_button = is_held,
                    SECOND_BUTTON => pen.report.second_button = is_held,
                    _ => {}
                }
            }
            Event::Frame { .. } if pen.is_near => {
                pen.report.tip.tilt = pen.tilt.map(|(right, down)| tilt_from_degrees(right, down));
                devices.reports.push(TabletReport::Pen(pen.report));
            }
            Event::Removed => {
                let was_near = pen.is_near;
                if let Some((tool, pen)) = devices.pens.remove(&tool.id()) {
                    if let Some(cursor) = pen.cursor {
                        cursor.destroy();
                    }
                    tool.destroy();
                }
                if was_near {
                    devices.reports.push(TabletReport::PenLeft);
                }
            }
            _ => {}
        }
    }
}

// --- The fingers --------------------------------------------------------------------

impl Dispatch<wl_touch::WlTouch, ()> for Devices {
    fn event(
        devices: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_touch::Event;
        match event {
            Event::Down {
                surface, id, x, y, ..
            } if devices.is_our_window(&surface) => {
                devices.fingers.push(id);
                devices.reports.push(TabletReport::FingerDown {
                    id,
                    position: place(x, y),
                    is_grabbed: false,
                });
            }
            Event::Motion { id, x, y, .. } if devices.fingers.contains(&id) => {
                devices.reports.push(TabletReport::FingerMoved {
                    id,
                    position: place(x, y),
                });
            }
            Event::Up { id, .. } if devices.fingers.contains(&id) => {
                devices.fingers.retain(|finger| *finger != id);
                devices.reports.push(TabletReport::FingerUp { id });
            }
            Event::Cancel => {
                devices.fingers.clear();
                devices.reports.push(TabletReport::FingersCancelled);
            }
            _ => {}
        }
    }
}

// --- What says nothing we need --------------------------------------------------------

/// Listens to nothing from an object that has to have a listener.
macro_rules! ignore_events {
    ($($object:ty, $event:ty);* $(;)?) => {
        $(impl Dispatch<$object, ()> for Devices {
            fn event(
                _: &mut Self,
                _: &$object,
                _: $event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        })*
    };
}

ignore_events! {
    ZwpTabletManagerV2, zwp_tablet_manager_v2::Event;
    ZwpTabletV2, zwp_tablet_v2::Event;
    ZwpTabletPadRingV2, zwp_tablet_pad_ring_v2::Event;
    ZwpTabletPadStripV2, zwp_tablet_pad_strip_v2::Event;
    WpCursorShapeManagerV1, wp_cursor_shape_manager_v1::Event;
    WpCursorShapeDeviceV1, wp_cursor_shape_device_v1::Event;
}

impl Dispatch<ZwpTabletPadV2, ()> for Devices {
    fn event(
        _: &mut Self,
        _: &ZwpTabletPadV2,
        _: zwp_tablet_pad_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    event_created_child!(Devices, ZwpTabletPadV2, [
        zwp_tablet_pad_v2::EVT_GROUP_OPCODE => (ZwpTabletPadGroupV2, ()),
    ]);
}

impl Dispatch<ZwpTabletPadGroupV2, ()> for Devices {
    fn event(
        _: &mut Self,
        _: &ZwpTabletPadGroupV2,
        _: zwp_tablet_pad_group_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    event_created_child!(Devices, ZwpTabletPadGroupV2, [
        zwp_tablet_pad_group_v2::EVT_RING_OPCODE => (ZwpTabletPadRingV2, ()),
        zwp_tablet_pad_group_v2::EVT_STRIP_OPCODE => (ZwpTabletPadStripV2, ()),
    ]);
}
