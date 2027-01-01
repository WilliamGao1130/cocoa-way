//! Minimal `zwp_text_input_v3` server bridged to the macOS input method.
//!
//! Smithay's own text-input module talks to an external input-method-v2 client
//! and discards requests when none is running, which does not fit a compositor
//! hosting the platform IME itself. This module keeps only the slice Cocoa-Way
//! needs: focus enter/leave, enable/disable, the cursor rectangle, preedit and
//! commit strings.

use smithay::reexports::wayland_protocols::wp::text_input::zv3::server::{
    zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
    zwp_text_input_v3::{self, ZwpTextInputV3},
};
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
    protocol::wl_surface::WlSurface,
};
use smithay::utils::{Logical, Rectangle};

use crate::messages::CompositorMessage;
use crate::state::AppState;

/// Text-input instances plus the surface that currently holds keyboard focus.
#[derive(Debug, Default)]
pub struct TextInputState {
    instances: Vec<Instance>,
    focus: Option<WlSurface>,
}

#[derive(Debug)]
struct Instance {
    object: ZwpTextInputV3,
    serial: u32,
    enabled: bool,
    cursor_rect: Option<Rectangle<i32, Logical>>,
    pending_enabled: Option<bool>,
    pending_rect: Option<Rectangle<i32, Logical>>,
}

impl TextInputState {
    pub fn register(display: &DisplayHandle) -> Self {
        display.create_global::<AppState, ZwpTextInputManagerV3, ()>(1, ());
        Self::default()
    }

    /// Follow the keyboard focus and emit `enter`/`leave` to matching clients.
    /// Returns true when the focused surface changed.
    pub fn set_focus(&mut self, focus: Option<WlSurface>) -> bool {
        if self.focus.as_ref().map(Resource::id) == focus.as_ref().map(Resource::id) {
            return false;
        }
        if let Some(old) = self.focus.take() {
            for instance in self
                .instances
                .iter_mut()
                .filter(|instance| instance.object.id().same_client_as(&old.id()))
            {
                instance.object.leave(&old);
                // Never reuse a caret from a surface that lost text input; a
                // stale rectangle parks the candidate window at the old caret.
                instance.cursor_rect = None;
                instance.pending_rect = None;
            }
        }
        if let Some(new) = focus.as_ref() {
            for instance in self
                .instances
                .iter()
                .filter(|instance| instance.object.id().same_client_as(&new.id()))
            {
                instance.object.enter(new);
            }
        }
        self.focus = focus;
        true
    }

    pub fn focus_surface(&self) -> Option<&WlSurface> {
        self.focus.as_ref()
    }

    /// Whether the focused client enabled text input.
    pub fn is_active(&self) -> bool {
        let Some(focus) = self.focus.as_ref() else {
            return false;
        };
        self.instances
            .iter()
            .any(|instance| instance.enabled && instance.object.id().same_client_as(&focus.id()))
    }

    /// Cursor rectangle in surface-local logical coordinates.
    pub fn active_cursor_rect(&self) -> Option<Rectangle<i32, Logical>> {
        let focus = self.focus.as_ref()?;
        self.instances
            .iter()
            .find(|instance| instance.enabled && instance.object.id().same_client_as(&focus.id()))
            .and_then(|instance| instance.cursor_rect)
    }

    /// Send an inline preedit; an empty string clears it.
    pub fn preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) -> bool {
        let Some(instance) = self.active_mut() else {
            return false;
        };
        let (begin, end) = cursor.unwrap_or((text.len(), text.len()));
        instance
            .object
            .preedit_string(Some(text.to_owned()), begin as i32, end as i32);
        instance.object.done(instance.serial);
        true
    }

    /// Commit final text to the focused text input.
    pub fn commit(&mut self, text: &str) -> bool {
        let Some(instance) = self.active_mut() else {
            return false;
        };
        instance.object.commit_string(Some(text.to_owned()));
        instance.object.done(instance.serial);
        true
    }

    fn active_mut(&mut self) -> Option<&mut Instance> {
        let focus_id = self.focus.as_ref()?.id();
        self.instances
            .iter_mut()
            .find(|instance| instance.enabled && instance.object.id().same_client_as(&focus_id))
    }

    fn add(&mut self, object: ZwpTextInputV3) {
        self.instances.push(Instance {
            object,
            serial: 0,
            enabled: false,
            cursor_rect: None,
            pending_enabled: None,
            pending_rect: None,
        });
    }

    fn remove(&mut self, object: &ZwpTextInputV3) {
        self.instances.retain(|instance| instance.object != *object);
    }

    /// Apply one client request; returns true when the active state changed.
    fn handle_request(
        &mut self,
        object: &ZwpTextInputV3,
        request: zwp_text_input_v3::Request,
    ) -> bool {
        let Some(instance) = self
            .instances
            .iter_mut()
            .find(|instance| instance.object == *object)
        else {
            return false;
        };
        match request {
            zwp_text_input_v3::Request::Enable => {
                instance.pending_enabled = Some(true);
                false
            }
            zwp_text_input_v3::Request::Disable => {
                instance.pending_enabled = Some(false);
                false
            }
            zwp_text_input_v3::Request::SetCursorRectangle {
                x,
                y,
                width,
                height,
            } => {
                instance.pending_rect = Some(Rectangle::new((x, y).into(), (width, height).into()));
                false
            }
            zwp_text_input_v3::Request::Commit => {
                // text-input-v3 is double buffered: apply on commit and keep the
                // serial the client will match in `done`.
                instance.serial = instance.serial.wrapping_add(1);
                let mut changed = false;
                if let Some(enabled) = instance.pending_enabled.take()
                    && instance.enabled != enabled
                {
                    instance.enabled = enabled;
                    if !enabled {
                        instance.cursor_rect = None;
                    }
                    changed = true;
                }
                if let Some(rect) = instance.pending_rect.take() {
                    instance.cursor_rect = Some(rect);
                    changed = true;
                }
                changed
            }
            _ => false,
        }
    }
}

impl GlobalDispatch<ZwpTextInputManagerV3, (), AppState> for AppState {
    fn bind(
        _state: &mut AppState,
        _handle: &DisplayHandle,
        _client: &Client,
        resource: New<ZwpTextInputManagerV3>,
        _global_data: &(),
        data_init: &mut DataInit<'_, AppState>,
    ) {
        data_init.init(resource, ());
    }
}

impl Dispatch<ZwpTextInputManagerV3, (), AppState> for AppState {
    fn request(
        state: &mut AppState,
        _client: &Client,
        _resource: &ZwpTextInputManagerV3,
        request: zwp_text_input_manager_v3::Request,
        _data: &(),
        _handle: &DisplayHandle,
        data_init: &mut DataInit<'_, AppState>,
    ) {
        if let zwp_text_input_manager_v3::Request::GetTextInput { id, seat: _ } = request {
            let object = data_init.init(id, ());
            state.text_input.add(object);
        }
    }
}

impl Dispatch<ZwpTextInputV3, (), AppState> for AppState {
    fn request(
        state: &mut AppState,
        _client: &Client,
        resource: &ZwpTextInputV3,
        request: zwp_text_input_v3::Request,
        _data: &(),
        _handle: &DisplayHandle,
        _data_init: &mut DataInit<'_, AppState>,
    ) {
        if state.text_input.handle_request(resource, request) {
            let _ = state.loop_signal.send(CompositorMessage::TextInputChanged);
        }
    }

    fn destroyed(state: &mut AppState, _client: ClientId, resource: &ZwpTextInputV3, _data: &()) {
        state.text_input.remove(resource);
        let _ = state.loop_signal.send(CompositorMessage::TextInputChanged);
    }
}
