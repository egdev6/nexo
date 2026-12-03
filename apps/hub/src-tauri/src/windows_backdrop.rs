//! Windows composition owned entirely by the UI thread. Never apply an HWND-wide backdrop.
use crate::window_clip::{self, Geometry, GeometryMatch, RoundedRect, Target};
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    sync::atomic::{AtomicU32, AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use tauri::{WebviewWindow, Window, WindowEvent};
use windows::{
    System::{DispatcherQueue, DispatcherQueueController},
    UI::Composition::{
        CompositionBackdropBrush, CompositionClip, CompositionEffectBrush,
        CompositionEffectFactory, Compositor, ContainerVisual, Desktop::DesktopWindowTarget,
        RectangleClip, SpriteVisual, Visual,
    },
    Win32::{
        Foundation::{E_UNEXPECTED, HWND},
        Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
        System::{
            Threading::GetCurrentThreadId,
            WinRT::{
                Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
                DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
                RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize,
            },
        },
        UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
            PeekMessageW, PostQuitMessage, QS_ALLINPUT, TranslateMessage, WM_QUIT,
        },
    },
    core::{BOOL, Interface, Result as WinResult},
};
use windows_numerics::Vector2;

type Result<T> = std::result::Result<T, String>;
static UI_THREAD: AtomicU32 = AtomicU32::new(0);
static DIAGNOSTICS: AtomicUsize = AtomicUsize::new(0);
const LAYER_COUNT: usize = 2;

#[derive(Clone, Copy)]
enum Pending {
    None,
    Hide,
    Destroy,
}

thread_local! {
    static STATE: RefCell<Option<Backend>> = const { RefCell::new(None) };
    static CLOSING: Cell<bool> = const { Cell::new(false) };
    static PENDING: [Cell<Pending>; LAYER_COUNT] =
        const { [const { Cell::new(Pending::None) }; LAYER_COUNT] };
}

fn diagnostic(message: impl std::fmt::Display) {
    let n = DIAGNOSTICS.fetch_add(1, Ordering::Relaxed);
    if n < 64 {
        let text: String = message
            .to_string()
            .replace(['\r', '\n'], " ")
            .chars()
            .take(300)
            .collect();
        eprintln!("Windows backdrop: {text}");
    } else if n == 64 {
        eprintln!("Windows backdrop: further repeated diagnostics suppressed");
    }
}
fn checked(context: &str, result: WinResult<()>) {
    if let Err(error) = result {
        diagnostic(format!("{context}: {error}"));
    }
}
pub fn initialize_ui_thread() {
    let id = unsafe { GetCurrentThreadId() };
    if let Err(old) = UI_THREAD.compare_exchange(0, id, Ordering::Relaxed, Ordering::Relaxed)
        && old != id
    {
        diagnostic("refusing to change composition UI thread");
    }
}
fn require_ui() -> Result<()> {
    if UI_THREAD.load(Ordering::Relaxed) == unsafe { GetCurrentThreadId() } {
        Ok(())
    } else {
        Err("Composition must run on the registered UI thread".into())
    }
}

#[derive(Clone, Copy)]
struct Snapshot {
    hwnd: isize,
    client: (u32, u32),
    outer: (u32, u32),
    visible: bool,
    scale: f64,
}
fn snapshot(window: &WebviewWindow) -> Result<Snapshot> {
    let client = window.inner_size().map_err(|error| error.to_string())?;
    let outer = window.outer_size().map_err(|error| error.to_string())?;
    Ok(Snapshot {
        hwnd: window.hwnd().map_err(|error| error.to_string())?.0 as isize,
        client: (client.width, client.height),
        outer: (outer.width, outer.height),
        visible: window.is_visible().map_err(|error| error.to_string())?,
        scale: window.scale_factor().map_err(|error| error.to_string())?,
    })
}

pub fn apply(window: &WebviewWindow, clip: Geometry, blur: u8, opacity: u8) -> Result<bool> {
    require_ui()?;
    let target = Target::from_label(window.label())
        .filter(|_| !CLOSING.with(Cell::get))
        .ok_or("Content backdrop is unavailable for this window or during shutdown")?;
    let geometry = snapshot(window)?;
    let sigma = window_clip::physical_sigma(blur, opacity, geometry.scale)?;
    match window_clip::geometry_match(clip.size, geometry.client, geometry.outer, geometry.visible)
    {
        GeometryMatch::Current => {}
        GeometryMatch::Stale => {
            hide(target);
            return Ok(false);
        }
        GeometryMatch::UnexpectedFrame => {
            hide(target);
            return Err("Unexpected native surface frame".into());
        }
    }
    let Some(sigma) = sigma else {
        // With blur off, a valid transparent HWND still displays the user's CSS tint.
        hide(target);
        return Ok(true);
    };
    let result = STATE.with(|state| {
        let mut state = state
            .try_borrow_mut()
            .map_err(|_| "Composition is handling a reentrant UI event")?;
        if state.is_none() {
            *state = Some(
                Backend::new().map_err(|error| format!("Composition initialization: {error}"))?,
            );
        }
        state
            .as_mut()
            .ok_or("Composition unavailable")?
            .apply(target, geometry, clip, sigma)
    });
    drain_pending();
    if let Err(error) = &result {
        diagnostic(error);
    }
    result.map(|()| true)
}

/// Called synchronously before publishing an animation phase or on resize.
pub fn hide(target: Target) {
    if let Err(error) = require_ui() {
        diagnostic(error);
        return;
    }
    queue_change(target, Pending::Hide);
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let Some(target) = Target::from_label(window.label()) else {
        return;
    };
    if UI_THREAD.load(Ordering::Relaxed) == 0 {
        return;
    }
    if let Err(error) = require_ui() {
        diagnostic(error);
        return;
    }
    let change = match event {
        WindowEvent::Destroyed => Pending::Destroy,
        // The DOM must supply a new matching clip after resize or a DPI transition.
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => Pending::Hide,
        _ => return,
    };
    queue_change(target, change);
}

fn queue_change(target: Target, change: Pending) {
    PENDING.with(|pending| {
        let slot = &pending[target as usize];
        if !matches!(slot.get(), Pending::Destroy) {
            slot.set(change);
        }
    });
    drain_pending();
}

fn drain_pending() {
    STATE.with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else {
            return;
        };
        if CLOSING.with(Cell::get)
            && let Some(backend) = state.as_mut()
        {
            backend.begin_shutdown();
            return;
        }
        PENDING.with(|pending| {
            for (index, slot) in pending.iter().enumerate() {
                let change = slot.replace(Pending::None);
                let Some(backend) = state.as_mut() else {
                    continue;
                };
                let layer = &mut backend.layers[index];
                match change {
                    Pending::Destroy => {
                        layer.take();
                    }
                    Pending::Hide => {
                        if let Some(layer) = layer {
                            checked("hide content backdrop", layer.root.SetOpacity(0.0));
                        }
                    }
                    Pending::None => {}
                }
            }
        });
    });
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}
struct Backend {
    // Each HWND has its own layer. Hiding or clipping one must not touch the other.
    layers: [Option<Layer>; LAYER_COUNT],
    compositor: Option<Compositor>,
    queue: Option<DispatcherQueue>,
    controller: Option<DispatcherQueueController>,
    shutdown: Option<Box<dyn FnMut() -> WinResult<bool>>>,
    apartment: Option<Apartment>,
    closing: bool,
}
impl Backend {
    fn new() -> WinResult<Self> {
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let mut backend = Self {
            layers: Default::default(),
            compositor: None,
            queue: None,
            controller: None,
            shutdown: None,
            apartment: Some(Apartment),
            closing: false,
        };
        backend.queue = Some(match DispatcherQueue::GetForCurrentThread() {
            Ok(queue) => queue,
            Err(error) if error.code().0 == 0 || error.code().0 == 0x80004003u32 as i32 => {
                let controller = unsafe {
                    CreateDispatcherQueueController(DispatcherQueueOptions {
                        dwSize: size_of::<DispatcherQueueOptions>() as u32,
                        threadType: DQTYPE_THREAD_CURRENT,
                        apartmentType: DQTAT_COM_NONE,
                    })?
                };
                backend.controller = Some(controller.clone());
                controller.DispatcherQueue()?
            }
            Err(error) => return Err(error),
        });
        backend.compositor = Some(Compositor::new()?);
        Ok(backend)
    }
    fn apply(
        &mut self,
        target: Target,
        geometry: Snapshot,
        clip: Geometry,
        sigma: f32,
    ) -> Result<()> {
        if self.closing {
            return Err("Composition is closing".into());
        }
        let compositor = self.compositor.as_ref().ok_or("Composition unavailable")?;
        let slot = &mut self.layers[target as usize];
        if slot
            .as_ref()
            .is_some_and(|layer| layer.hwnd != geometry.hwnd)
        {
            slot.take();
        }
        if slot.is_none() {
            *slot = Some(
                Layer::new(compositor, geometry.hwnd, target).map_err(|error| error.to_string())?,
            );
        }
        let layer = slot.as_mut().ok_or("Composition unavailable")?;
        layer
            .root
            .SetOpacity(0.0)
            .map_err(|error| error.to_string())?;
        layer
            .update(compositor, clip, sigma)
            .map_err(|error| error.to_string())?;
        layer
            .root
            .SetOpacity(1.0)
            .map_err(|error| error.to_string())
    }
    fn begin_shutdown(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.layers = Default::default();
        if let Some(compositor) = self.compositor.take() {
            checked("close compositor", compositor.Close());
        }
        if let Some(controller) = &self.controller {
            match controller.ShutdownQueueAsync() {
                Ok(action) => {
                    self.shutdown = Some(Box::new(move || {
                        if action.Status()?.0 == 0 {
                            return Ok(false);
                        }
                        action.GetResults()?;
                        Ok(true)
                    }))
                }
                Err(error) => diagnostic(format!("request queue shutdown: {error}")),
            }
        }
    }
    fn finish_shutdown(&mut self) {
        if self.apartment.is_none() {
            return;
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut finished = self.controller.is_none();
        let mut quit = None;
        while let Some(poll) = self.shutdown.as_mut() {
            match poll() {
                Ok(true) => {
                    finished = true;
                    break;
                }
                Ok(false) => {}
                Err(error) => {
                    diagnostic(format!("queue shutdown completion: {error}"));
                    break;
                }
            }
            if Instant::now() >= deadline {
                break;
            }
            let mut message = MSG::default();
            for _ in 0..64 {
                if Instant::now() >= deadline
                    || !unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool()
                {
                    break;
                }
                if message.message == WM_QUIT {
                    quit = Some(message.wParam.0 as i32);
                } else {
                    unsafe {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(10) as u32;
            if unsafe {
                MsgWaitForMultipleObjectsEx(None, remaining, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            }
            .0 == u32::MAX
            {
                diagnostic("queue shutdown message wait failed");
                break;
            }
        }
        if let Some(code) = quit {
            unsafe { PostQuitMessage(code) };
        }
        if !finished {
            diagnostic(
                "owned queue failed to finish within 2s; retaining queue/apartment until process exit",
            );
            std::mem::forget(self.shutdown.take());
            std::mem::forget(self.controller.take());
            std::mem::forget(self.queue.take());
            std::mem::forget(self.apartment.take());
            return;
        }
        self.shutdown.take();
        self.controller.take();
        self.queue.take();
        self.apartment.take();
    }
}
impl Drop for Backend {
    fn drop(&mut self) {
        self.begin_shutdown();
        self.finish_shutdown();
    }
}

// Public D2D effect graph adapter, ported from Quorb; no capture or private API.
mod gaussian {
    use std::sync::Mutex;
    use windows::{
        Foundation::{IPropertyValue, PropertyValue},
        Graphics::Effects::{
            IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource,
            IGraphicsEffectSource_Impl,
        },
        UI::Composition::CompositionEffectSourceParameter,
        Win32::System::WinRT::Graphics::Direct2D::{
            GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
            IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
        },
        core::{GUID, HRESULT, HSTRING, Interface, PCWSTR, implement},
    };
    type Result<T> = windows::core::Result<T>;
    fn invalid() -> windows::core::Error {
        windows::core::Error::from_hresult(HRESULT(0x80070057u32 as i32))
    }
    #[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
    struct Gaussian {
        name: Mutex<HSTRING>,
        sigma: f32,
        source: IGraphicsEffectSource,
    }
    impl IGraphicsEffect_Impl for Gaussian_Impl {
        fn Name(&self) -> Result<HSTRING> {
            Ok(self.name.lock().map_err(|_| invalid())?.clone())
        }
        fn SetName(&self, value: &HSTRING) -> Result<()> {
            *self.name.lock().map_err(|_| invalid())? = value.clone();
            Ok(())
        }
    }
    impl IGraphicsEffectSource_Impl for Gaussian_Impl {}
    impl IGraphicsEffectD2D1Interop_Impl for Gaussian_Impl {
        fn GetEffectId(&self) -> Result<GUID> {
            Ok(GUID::from_u128(0x1feb6d69_2fe6_4ac9_8c58_1d7f93e7a6a5))
        }
        fn GetNamedPropertyMapping(
            &self,
            name: &PCWSTR,
            index: *mut u32,
            mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
        ) -> Result<()> {
            if name.is_null() || index.is_null() || mapping.is_null() {
                return Err(invalid());
            }
            let property = match unsafe { name.to_string()? }.as_str() {
                "StandardDeviation" => 0,
                "Optimization" => 1,
                "BorderMode" => 2,
                _ => return Err(invalid()),
            };
            unsafe {
                *index = property;
                *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
            }
            Ok(())
        }
        fn GetPropertyCount(&self) -> Result<u32> {
            Ok(3)
        }
        fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
            match index {
                0 => PropertyValue::CreateSingle(self.sigma)?.cast(),
                1 | 2 => PropertyValue::CreateUInt32(1)?.cast(),
                _ => Err(invalid()),
            }
        }
        fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
            if index != 0 {
                return Err(invalid());
            }
            Ok(self.source.clone())
        }
        fn GetSourceCount(&self) -> Result<u32> {
            Ok(1)
        }
    }
    pub fn create(sigma: f32) -> Result<IGraphicsEffect> {
        if !sigma.is_finite() || sigma <= 0.0 {
            return Err(invalid());
        }
        Ok(Gaussian {
            name: Mutex::new(HSTRING::from("RawGaussian")),
            sigma,
            source: CompositionEffectSourceParameter::Create(&HSTRING::from("rawBackdrop"))?
                .cast()?,
        }
        .into())
    }
}

struct BrushResources {
    source: Option<CompositionBackdropBrush>,
    factory: Option<CompositionEffectFactory>,
    effect: Option<CompositionEffectBrush>,
    sigma: Option<f32>,
}
impl BrushResources {
    fn empty() -> Self {
        Self {
            source: None,
            factory: None,
            effect: None,
            sigma: None,
        }
    }
    fn install(compositor: &Compositor, sigma: f32, host: bool) -> WinResult<Self> {
        let mut graph = Self::empty();
        // The widget must sample the desktop behind its HWND, not the contents of
        // a WebView2/render pass above the sprite. Keep the flyout's existing brush.
        graph.source = Some(if host {
            compositor.CreateHostBackdropBrush()?
        } else {
            compositor.CreateBackdropBrush()?
        });
        graph.factory = Some(compositor.CreateEffectFactory(&gaussian::create(sigma)?)?);
        graph.effect = Some(graph.factory.as_ref().unwrap().CreateBrush()?);
        graph.effect.as_ref().unwrap().SetSourceParameter(
            &windows::core::HSTRING::from("rawBackdrop"),
            graph.source.as_ref().unwrap(),
        )?;
        graph.sigma = Some(sigma);
        Ok(graph)
    }

    fn effect(&self) -> WinResult<&CompositionEffectBrush> {
        self.effect
            .as_ref()
            .ok_or_else(|| windows::core::Error::from_hresult(E_UNEXPECTED))
    }
}
impl Drop for BrushResources {
    fn drop(&mut self) {
        if let Some(effect) = self.effect.take() {
            checked("close Gaussian effect", effect.Close());
        }
        if let Some(factory) = self.factory.take() {
            checked("close Gaussian factory", factory.Close());
        }
        if let Some(source) = self.source.take() {
            checked("close backdrop source", source.Close());
        }
    }
}

fn create_with_host_attribute<T>(
    enable: impl FnOnce() -> WinResult<()>,
    create: impl FnOnce(bool) -> WinResult<T>,
) -> WinResult<T> {
    let result = enable();
    let host = result.is_ok();
    checked("optional host backdrop attribute", result);
    create(host)
}

struct ClippedSprite {
    visual: SpriteVisual,
    clip: RectangleClip,
}

impl ClippedSprite {
    fn new(
        compositor: &Compositor,
        rect: RoundedRect,
        size: Vector2,
        brush: &CompositionEffectBrush,
    ) -> WinResult<Self> {
        let corner = Vector2 {
            X: rect.radius,
            Y: rect.radius,
        };
        let clip = compositor.CreateRectangleClipWithSidesAndRadius(
            rect.x as f32,
            rect.y as f32,
            (rect.x + rect.width) as f32,
            (rect.y + rect.height) as f32,
            corner,
            corner,
            corner,
            corner,
        )?;
        let sprite = Self {
            visual: compositor.CreateSpriteVisual()?,
            clip,
        };
        sprite.visual.SetSize(size)?;
        sprite.visual.SetClip(&sprite.clip)?;
        sprite.visual.SetBrush(brush)?;
        Ok(sprite)
    }
}

impl Drop for ClippedSprite {
    fn drop(&mut self) {
        checked("close sprite", self.visual.Close());
        checked("close clip", self.clip.Close());
    }
}

struct Layer {
    hwnd: isize,
    target: Option<DesktopWindowTarget>,
    root: ContainerVisual,
    sprites: Vec<ClippedSprite>,
    brush: BrushResources,
    host: bool,
    geometry: Option<Geometry>,
}
impl Layer {
    fn new(compositor: &Compositor, hwnd: isize, target: Target) -> WinResult<Self> {
        create_with_host_attribute(
            || {
                let enabled = BOOL(1);
                unsafe {
                    DwmSetWindowAttribute(
                        HWND(hwnd as _),
                        DWMWA_USE_HOSTBACKDROPBRUSH,
                        (&enabled as *const BOOL).cast(),
                        size_of::<BOOL>() as u32,
                    )
                }
            },
            |host| {
                Self::create_visuals(
                    compositor,
                    hwnd,
                    host && matches!(target, Target::QuickActions),
                )
            },
        )
    }

    fn create_visuals(compositor: &Compositor, hwnd: isize, host: bool) -> WinResult<Self> {
        let mut layer = Self {
            hwnd,
            target: None,
            root: compositor.CreateContainerVisual()?,
            sprites: Vec::new(),
            brush: BrushResources::empty(),
            host,
            geometry: None,
        };
        layer.root.SetOpacity(0.0)?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(HWND(hwnd as _), false)? };
        layer.target = Some(target.clone());
        target.SetRoot(&layer.root)?;
        Ok(layer)
    }

    fn update(&mut self, compositor: &Compositor, geometry: Geometry, sigma: f32) -> WinResult<()> {
        let replacement = (self.brush.sigma != Some(sigma))
            .then(|| BrushResources::install(compositor, sigma, self.host))
            .transpose()?;
        let brush = replacement.as_ref().unwrap_or(&self.brush).effect()?;
        if self.geometry.as_ref() != Some(&geometry) {
            let size = Vector2 {
                X: geometry.size.0 as f32,
                Y: geometry.size.1 as f32,
            };
            let sprites = std::iter::once(geometry.primary)
                .chain(geometry.panel)
                .map(|rect| ClippedSprite::new(compositor, rect, size, brush))
                .collect::<WinResult<Vec<_>>>()?;
            // Disjoint clipped sprites leave everything between the two surfaces
            // untouched. Keep the original root clip for the single-shape flyout.
            if geometry.panel.is_some() {
                self.root.SetClip(None::<&CompositionClip>)?;
            } else {
                self.root.SetClip(&sprites[0].clip)?;
            }
            self.root.SetSize(size)?;
            let children = self.root.Children()?;
            children.RemoveAll()?;
            for sprite in &sprites {
                children.InsertAtTop(&sprite.visual)?;
            }
            self.sprites = sprites;
            self.geometry = Some(geometry);
        } else if replacement.is_some() {
            for sprite in &self.sprites {
                sprite.visual.SetBrush(brush)?;
            }
        }
        if let Some(replacement) = replacement {
            self.brush = replacement;
        }
        Ok(())
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        if let Some(target) = self.target.take() {
            checked("detach root", target.SetRoot(None::<&Visual>));
            checked("close target", target.Close());
        }
        checked(
            "remove backdrop children",
            self.root
                .Children()
                .and_then(|children| children.RemoveAll()),
        );
        checked("close backdrop root", self.root.Close());
        self.sprites.clear();
        self.brush = BrushResources::empty();
    }
}

pub fn begin_shutdown() {
    if let Err(error) = require_ui() {
        diagnostic(error);
        return;
    }
    CLOSING.with(|closing| closing.set(true));
    drain_pending();
}
pub fn finish_shutdown() {
    if let Err(error) = require_ui() {
        diagnostic(error);
        return;
    }
    begin_shutdown();
    let backend = STATE.with(|state| {
        state
            .try_borrow_mut()
            .ok()
            .and_then(|mut state| state.take())
    });
    if let Some(mut backend) = backend {
        backend.finish_shutdown();
    }
}

#[cfg(test)]
mod host_attribute_contract_tests {
    use super::*;
    use windows::core::{Error, HRESULT};
    #[test]
    fn unsupported_host_attribute_still_attempts_the_gaussian_layer_and_preserves_errors() {
        for unsupported in [HRESULT(0x80070057u32 as i32), HRESULT(0x80004001u32 as i32)] {
            let calls = RefCell::new(Vec::new());
            let result = create_with_host_attribute(
                || {
                    calls.borrow_mut().push("host");
                    Err(Error::from_hresult(unsupported))
                },
                |host| {
                    assert!(!host);
                    calls.borrow_mut().push("gaussian");
                    Ok("layer")
                },
            );
            assert_eq!(calls.into_inner(), ["host", "gaussian"]);
            assert_eq!(result.ok(), Some("layer"));
            let failure = HRESULT(0x8007000Eu32 as i32);
            let result = create_with_host_attribute::<()>(
                || Err(Error::from_hresult(unsupported)),
                |_| Err(Error::from_hresult(failure)),
            );
            assert_eq!(result.unwrap_err().code(), failure);
        }
    }
}
