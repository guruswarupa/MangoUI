//! Wayland protocol handlers for `MangoWm`.

use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::wayland::dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier};
use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    delegate_dispatch2,
    desktop::{
        LayerSurface, PopupKind, Window, WindowSurfaceType, find_popup_root_surface, get_popup_toplevel_coords,
        layer_map_for_output,
    },
    output::Output,
    input::{
        Seat, SeatHandler, SeatState,
        dnd::{DnDGrab, DndGrabHandler, GrabType, Source},
        pointer::{CursorImageStatus, Focus},
    },
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
            shell::server::xdg_toplevel,
        },
        wayland_server::{
            Client, Resource,
            protocol::{wl_buffer, wl_output, wl_seat, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Rectangle, SERIAL_COUNTER, Serial},
    wayland::{
        buffer::BufferHandler,
        compositor::{CompositorClientState, CompositorHandler, CompositorState, get_parent, is_sync_subsurface},
        output::OutputHandler,
        pointer_constraints::PointerConstraintsHandler,
        selection::{
            SelectionHandler,
            data_device::{DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler, set_data_device_focus},
            wlr_data_control::{DataControlHandler, DataControlState},
        },
        shell::{
            wlr_layer::{
                KeyboardInteractivity, Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData, WlrLayerShellHandler,
                WlrLayerShellState,
            },
            xdg::{
                PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
                decoration::XdgDecorationHandler,
            },
        },
        shm::{ShmHandler, ShmState},
    },
};

use crate::{
    element::WindowElement,
    grabs::GrabKind,
    state::{ClientState, MangoWm},
};

const BTN_LEFT: u32 = 0x110;

impl CompositorHandler for MangoWm {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        self.needs_redraw = true;
        on_commit_buffer_handler::<Self>(surface);
        // The drag icon's hotspot arrives as the offset of its attach.
        if self.dnd_icon.as_ref() == Some(surface) {
            let delta = smithay::wayland::compositor::with_states(surface, |states| {
                states.cached_state.get::<smithay::wayland::compositor::SurfaceAttributes>().current().buffer_delta.take()
            });
            if let Some(delta) = delta {
                self.dnd_offset += delta;
            }
        }
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(window) = self.space.elements().find(|w| w.toplevel().unwrap().wl_surface() == &root) {
                window.on_commit();
                window.sync_title();
            }
            self.fit_new_window(&root);
        }

        // First commit of a toplevel: tell it its initial size/state.
        if let Some(window) = self.space.elements().find(|w| w.toplevel().unwrap().wl_surface() == surface) {
            let toplevel = window.toplevel().unwrap();
            if !toplevel.is_initial_configure_sent() {
                toplevel.send_configure();
            }
        }

        if self.commit_layer(surface) {
            self.refresh_pointer_focus();
        }

        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(xdg)) = self.popups.find_popup(surface) {
            if !xdg.is_initial_configure_sent() {
                xdg.send_configure().expect("initial popup configure");
            }
        }
    }
}

/// Marks a window that has been fitted to the screen: it is done once, after which it is the person's to move.
struct Fitted;

impl MangoWm {
    /// A window's size is only known once it has drawn. One that does not fit where it was put, like a browser's Open and
    /// Save windows on a small screen, is moved and if need be made smaller, so that its buttons can be reached.
    fn fit_new_window(&mut self, surface: &WlSurface) {
        let Some(window) = self.space.elements().find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == surface)).cloned() else { return };
        let size = smithay::desktop::space::SpaceElement::geometry(&window).size;
        if size.w <= 0 || window.client_geometry().size.h <= 0 || !window.0.user_data().insert_if_missing(|| Fitted) {
            return;
        }
        if window.is_fullscreen() || window.restore_point().is_some() {
            return;
        }
        let (Some(output), Some(at)) = (self.space.outputs().next(), self.space.element_location(&window)) else { return };
        let zone = layer_map_for_output(output).non_exclusive_zone();
        let rect = fit(Rectangle::new(at, size), zone);
        if rect.size != size {
            if let Some(top) = window.toplevel() {
                let title = size.h - window.client_geometry().size.h;
                top.with_pending_state(|s| s.size = Some((rect.size.w, rect.size.h - title).into()));
                top.send_pending_configure();
            }
        }
        if rect.loc != at {
            self.space.map_element(window, rect.loc, false);
        }
    }
}

/// `window` as it is if it lies inside `zone`, else moved (and shrunk, if it is larger) until it does.
fn fit(window: Rectangle<i32, Logical>, zone: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    let (w, h) = (window.size.w.min(zone.size.w), window.size.h.min(zone.size.h));
    let x = window.loc.x.min(zone.loc.x + zone.size.w - w).max(zone.loc.x);
    let y = window.loc.y.min(zone.loc.y + zone.size.h - h).max(zone.loc.y);
    Rectangle::new((x, y).into(), (w, h).into())
}

#[cfg(test)]
mod fit_tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn a_window_ends_up_inside_the_free_area() {
        let zone = rect(0, 28, 1366, 660);
        assert_eq!(fit(rect(60, 68, 800, 500), zone), rect(60, 68, 800, 500));
        assert_eq!(fit(rect(168, 68, 1300, 500), zone), rect(66, 68, 1300, 500));
        assert_eq!(fit(rect(168, 68, 1600, 900), zone), zone);
    }
}

impl BufferHandler for MangoWm {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl ShmHandler for MangoWm {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl XdgShellHandler for MangoWm {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn toplevel_destroyed(&mut self, _surface: ToplevelSurface) {
        self.needs_redraw = true;
        self.focus_dirty = true;
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.needs_redraw = true;
        // Ask for server-side decoration: Mango OS draws the title bar with the traffic lights.
        surface.with_pending_state(|s| s.decoration_mode = Some(DecorationMode::ServerSide));
        // How much room there is, so that a window does not open bigger than the screen.
        if let Some(output) = self.space.outputs().next() {
            let room = layer_map_for_output(output).non_exclusive_zone().size;
            surface.with_pending_state(|s| s.bounds = Some((room.w, room.h - crate::deco::TITLE_H).into()));
        }
        // Cascade new windows inside the area the bar and Dock leave free.
        let n = self.space.elements().count() as i32;
        let origin = self
            .space
            .outputs()
            .next()
            .map(|o| layer_map_for_output(o).non_exclusive_zone().loc)
            .unwrap_or_default();
        let wl = surface.wl_surface().clone();
        let window = WindowElement(Window::new_wayland_window(surface));
        let at = (origin.x + 60 + 36 * n, origin.y + 40 + 36 * n);
        tracing::info!(target: "mango_wm", "new window #{n} at {at:?}");
        self.space.map_element(window, at, true);
        // A new window takes the keyboard, like on any desktop.
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, Some(wl), SERIAL_COUNTER.next_serial());
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.needs_redraw = true;
        self.unconstrain_popup(&surface);
        let _ = self.popups.track_popup(PopupKind::Xdg(surface));
    }

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for(surface.wl_surface()) {
            if window.restore_point().is_none() {
                self.toggle_maximize(&window);
            }
        }
    }

    // Full screen (video players, games): the window covers the screen, bar and Dock included, and gives it back on request.
    fn fullscreen_request(&mut self, surface: ToplevelSurface, _output: Option<wl_output::WlOutput>) {
        let Some(window) = self.window_for(surface.wl_surface()) else { return };
        let Some(output) = self.space.outputs().next().cloned() else { return };
        let Some(screen) = self.space.output_geometry(&output) else { return };
        if window.restore_point().is_none() {
            let here = self.space.element_location(&window).unwrap_or_default();
            window.set_restore_point(Some((here, window.client_geometry().size)));
        }
        surface.with_pending_state(|s| {
            s.states.set(xdg_toplevel::State::Fullscreen);
            s.decoration_mode = Some(DecorationMode::ClientSide);
            s.size = Some(screen.size);
        });
        surface.send_pending_configure();
        self.space.map_element(window.clone(), screen.loc, true);
        self.space.raise_element(&window, true);
        self.needs_redraw = true;
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        let Some(window) = self.window_for(surface.wl_surface()) else { return };
        surface.with_pending_state(|s| {
            s.states.unset(xdg_toplevel::State::Fullscreen);
            s.decoration_mode = Some(DecorationMode::ServerSide);
        });
        if window.restore_point().is_some() {
            self.toggle_maximize(&window);
        } else {
            surface.send_pending_configure();
        }
        self.needs_redraw = true;
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for(surface.wl_surface()) {
            if window.restore_point().is_some() {
                self.toggle_maximize(&window);
            }
        }
    }

    // A client asks to be moved (the user pressed on its title bar).
    fn move_request(&mut self, surface: ToplevelSurface, _seat: wl_seat::WlSeat, serial: Serial) {
        let Some(window) = self.window_for(surface.wl_surface()) else { return };
        let Some(initial_location) = self.space.element_location(&window) else { return };
        if self.seat.get_pointer().is_some_and(|p| p.has_grab(serial)) {
            self.begin_grab(window, GrabKind::Move { initial_location }, BTN_LEFT, serial);
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        use xdg_toplevel::ResizeEdge as E;
        let edges = match edges {
            E::Left => (true, false, false, false),
            E::Right => (false, true, false, false),
            E::Top => (false, false, true, false),
            E::Bottom => (false, false, false, true),
            E::TopLeft => (true, false, true, false),
            E::TopRight => (false, true, true, false),
            E::BottomLeft => (true, false, false, true),
            _ => (false, true, false, true),
        };
        let Some(window) = self.window_for(surface.wl_surface()) else { return };
        if self.seat.get_pointer().is_some_and(|p| p.has_grab(serial)) {
            let initial_size = window.client_geometry().size;
            let initial_location = self.space.element_location(&window).unwrap_or_default();
            self.begin_grab(window, GrabKind::Resize { initial_size, initial_location, edges }, BTN_LEFT, serial);
        }
    }
}

impl MangoWm {
    fn window_for(&self, surface: &WlSurface) -> Option<WindowElement> {
        self.space.elements().find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == surface)).cloned()
    }

    fn unconstrain_popup(&self, popup: &PopupSurface) {
        let Ok(root) = find_popup_root_surface(&PopupKind::Xdg(popup.clone())) else { return };
        let Some(window) = self.space.elements().find(|w| w.toplevel().unwrap().wl_surface() == &root) else {
            return;
        };
        let Some(output) = self.space.outputs().next() else { return };
        let output_geo = self.space.output_geometry(output).unwrap();
        let window_geo = self.space.element_geometry(window).unwrap();

        let mut target = output_geo;
        target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        target.loc -= window_geo.loc;
        popup.with_pending_state(|state| state.geometry = state.positioner.get_unconstrained_geometry(target));
    }
}

impl SeatHandler for MangoWm {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<MangoWm> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, _image: CursorImageStatus) {}

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let dh = &self.display_handle;
        let client = focused.and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, client);
    }
}

impl PointerConstraintsHandler for MangoWm {}
impl OutputHandler for MangoWm {}

impl SelectionHandler for MangoWm {
    type SelectionUserData = ();
}

impl DataDeviceHandler for MangoWm {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.data_device_state
    }
}

impl DataControlHandler for MangoWm {
    fn data_control_state(&mut self) -> &mut DataControlState {
        &mut self.data_control_state
    }
}

impl DndGrabHandler for MangoWm {}
impl WaylandDndGrabHandler for MangoWm {
    fn dnd_requested<S: Source>(
        &mut self,
        source: S,
        icon: Option<WlSurface>,
        seat: Seat<Self>,
        serial: Serial,
        type_: GrabType,
    ) {
        // The picture that follows the pointer while an app (or a file) is dragged.
        self.dnd_icon = icon;
        self.dnd_offset = (0, 0).into();
        self.needs_redraw = true;
        match type_ {
            GrabType::Pointer => {
                let ptr = seat.get_pointer().unwrap();
                let start_data = ptr.grab_start_data().unwrap();
                let grab = DnDGrab::new_pointer(&self.display_handle, start_data, source, seat);
                ptr.set_grab(self, grab, serial, Focus::Keep);
            }
            GrabType::Touch => source.cancel(),
        }
    }
}


impl WlrLayerShellHandler for MangoWm {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        wl_output: Option<wl_output::WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        let output = wl_output
            .as_ref()
            .and_then(Output::from_resource)
            .or_else(|| self.space.outputs().next().cloned());
        let Some(output) = output else { return };
        self.needs_redraw = true;
        tracing::info!(target: "mango_wm", "layer surface: {namespace}");
        let mut map = layer_map_for_output(&output);
        map.map_layer(&LayerSurface::new(surface, namespace)).expect("map layer");
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        self.needs_redraw = true;
        self.focus_dirty = true;
        if let Some(keyboard) = self.seat.get_keyboard() {
            if keyboard.current_focus().as_ref() == Some(surface.wl_surface()) {
                let top = self.space.elements().last().and_then(|w| w.toplevel().map(|t| t.wl_surface().clone()));
                keyboard.set_focus(self, top, SERIAL_COUNTER.next_serial());
            }
        }
        for output in self.space.outputs() {
            let mut map = layer_map_for_output(output);
            let layer = map.layers().find(|l| l.layer_surface() == &surface).cloned();
            if let Some(layer) = layer {
                map.unmap_layer(&layer);
                break;
            }
        }
        self.refresh_pointer_focus();
    }
}

impl MangoWm {
    /// On commit of a layer surface: re-arrange the output's layers and send the first configure.
    fn commit_layer(&mut self, surface: &WlSurface) -> bool {
        let mut found = false;
        let mut take_focus: Option<WlSurface> = None;
        for output in self.space.outputs() {
            let mut map = layer_map_for_output(output);
            let Some(layer) = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL).cloned() else {
                continue;
            };
            found = true;
            let sent = smithay::wayland::compositor::with_states(surface, |states| {
                states.data_map.get::<LayerSurfaceData>().unwrap().lock().unwrap().initial_configure_sent
            });
            map.arrange();
            if !sent {
                layer.layer_surface().send_configure();
                if layer.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive {
                    // Launcher / menus: they take the keyboard until they close.
                    take_focus = Some(layer.wl_surface().clone());
                }
            }
            break;
        }
        if let (Some(focus), Some(keyboard)) = (take_focus, self.seat.get_keyboard()) {
            keyboard.set_focus(self, Some(focus), SERIAL_COUNTER.next_serial());
        }
        found
    }
}

impl XdgDecorationHandler for MangoWm {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        toplevel.with_pending_state(|s| s.decoration_mode = Some(DecorationMode::ServerSide));
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    // Mango OS always draws the title bar, whatever the client asks for.
    fn request_mode(&mut self, toplevel: ToplevelSurface, _mode: DecorationMode) {
        self.new_decoration(toplevel);
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        self.new_decoration(toplevel);
    }

    fn decoration_destroyed(&mut self, _toplevel: ToplevelSurface) {}
}

impl DmabufHandler for MangoWm {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }
    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        self.dmabuf_pending.push((dmabuf, notifier));
    }
}

delegate_dispatch2!(MangoWm);
