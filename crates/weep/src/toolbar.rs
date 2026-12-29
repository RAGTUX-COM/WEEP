//! The row above the islands: Fleet's top bar. Left to right: the logo,
//! the main menu, the three panel toggles, a separator, the tools grid and
//! the collaboration button; the window title (workspace name and git
//! branch) centred on the window; the smart mode, run, search, notifications
//! and settings buttons on the right. On Windows the toolbar is also the
//! window's caption: the three caption buttons sit at its right end and the
//! empty parts drag the window (`docs/fleet-probe.md`, batch 1). On macOS
//! the toolbar is the window's title bar too: the system's traffic lights sit
//! at its left end in place of the logo and the main menu button (the main
//! menu has no button there), and the empty parts drag the window and zoom it
//! on a double click (fourteenth pass).

use crate::actions::{
    CaptionClose, GotoEverything, GotoTool, RunAndDebug, ShowMainMenu, ShowSettingsMenu,
    ToggleNotifications,
};
use crate::assets::icon;
use crate::skin::{self, Skin};
use crate::theme::{center_remainder, Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    div, prelude::*, px, AnyElement, App, DispatchPhase, Div, ElementId, HitboxBehavior, Hsla,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Rgba, SharedString,
    Stateful, Window, WindowControlArea,
};

/// M10 (start-forms): the bar over the startup page, which has no workspace:
/// the logo (not on macOS, as the workspace's bar), the system's controls
/// (Windows' caption buttons, room for macOS's traffic lights and its drag
/// area). Fleet's bar there keeps its menu, panel toggles, Tools, search,
/// bell and settings (`f-startpage.png`); WEEP's would do nothing without a
/// workspace, so it leaves them out.
pub fn render_bare(
    caption: Caption,
    traffic_lights: bool,
    maximized: bool,
    theme: &Theme,
    m: &Metrics,
) -> impl IntoElement {
    let theme = theme.clone();
    let m = *m;
    skin::with_window(move |window, cx| {
        let empty = (traffic_lights || caption == Caption::Linux).then(|| empty_part(window, cx));
        let tui = Skin::current(cx) == Skin::Tui;
        let m = if !tui && caption == Caption::Windows {
            windows_toolbar(m, window.scale_factor())
        } else {
            m
        };
        let height = if tui {
            tui_height(window, cx)
        } else {
            px(m.toolbar_height)
        };
        div()
            .id("toolbar")
            .h(height)
            .w_full()
            .flex_shrink_0()
            .relative()
            .flex()
            .items_center()
            .pl(px(if traffic_lights {
                crate::theme::metrics::TRAFFIC_LIGHTS_WIDTH
            } else {
                m.toolbar_pad_x
            }))
            .when(caption == Caption::Windows, |d| {
                d.window_control_area(WindowControlArea::Drag)
            })
            .children(empty)
            .when(!cfg!(target_os = "macos") && !tui, |d| {
                d.child(logo(&m, window, cx))
            })
            .child(div().flex_1())
            .when(caption.shown(), |d| {
                d.child(caption_group(caption, &m).children([
                    caption_button(
                        "caption-minimize",
                        "weep/caption-minimize",
                        WindowControlArea::Min,
                        caption,
                        &theme,
                        &m,
                    ),
                    caption_button(
                        "caption-maximize",
                        if maximized {
                            "weep/caption-restore"
                        } else {
                            "weep/caption-maximize"
                        },
                        WindowControlArea::Max,
                        caption,
                        &theme,
                        &m,
                    ),
                    caption_button(
                        "caption-close",
                        "weep/caption-close",
                        WindowControlArea::Close,
                        caption,
                        &theme,
                        &m,
                    ),
                ]))
            })
            .into_any_element()
    })
}

/// A 28 px icon button with a hover wash: Fleet's ghost button.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon_path: &str,
    theme: &Theme,
    m: &Metrics,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(m.toolbar_button))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4. * m.zoom))
        .cursor_pointer()
        // Above the caption's drag area, so a click is the button's.
        .occlude()
        .hover(|s| s.bg(theme.ghost_hovered))
        .active(|s| s.bg(theme.ghost_pressed))
        .child(icon(icon_path, m.icon_size, theme.icon_primary))
}

/// The logo at the bar's left end: Noto's face as Noto draws it, in its own
/// colours, at the toolbar icons' 16 px and on their centre line
/// (`LOGO_SIZE`). gpui's `svg` is a one-colour mask, so the logo is an image:
/// drawn from the file at the very device pixels it shows on
/// ([`logo_image`]), since `img` on the path renders the file at twice its
/// 16 px whatever the zoom and the display's scale, and stretched past that
/// the face was fuzzy.
fn logo(m: &Metrics, window: &Window, cx: &mut App) -> Div {
    let pixels = logo_pixels(m.logo_size, window.scale_factor());
    let image = match logo_image(pixels, cx) {
        Some(image) => gpui::img(image),
        None => gpui::img(LOGO_PATH),
    };
    div()
        .size(px(m.toolbar_button))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .pr(px(m.logo_inset_right))
        .child(image.size(px(m.logo_size)).flex_shrink_0())
}

const LOGO_PATH: &str = "icons/noto/logo-toolbar.svg";

/// The logo drawn at each size asked for so far, by its side in device pixels.
#[derive(Default)]
struct LogoImages(std::collections::HashMap<u32, std::sync::Arc<gpui::RenderImage>>);

impl gpui::Global for LogoImages {}

/// The side of the logo's bitmap in device pixels: its size (the zoom in it)
/// times the display's scale.
fn logo_pixels(size: f32, scale: f32) -> u32 {
    (size * scale).round().max(1.) as u32
}

/// What gpui's renderer is asked to scale the file by for a bitmap `pixels`
/// wide: it draws at twice the factor over the file's own width and cuts the
/// product down to a whole number, hence the quarter pixel over.
fn logo_factor(pixels: u32) -> f32 {
    (pixels as f32 + 0.25) / (crate::theme::metrics::LOGO_SIZE * gpui::SMOOTH_SVG_SCALE_FACTOR)
}

/// The logo as a bitmap `pixels` wide, drawn once a size.
fn logo_image(pixels: u32, cx: &mut App) -> Option<std::sync::Arc<gpui::RenderImage>> {
    if let Some(image) = cx.try_global::<LogoImages>().and_then(|l| l.0.get(&pixels)) {
        return Some(image.clone());
    }
    let bytes = cx.asset_source().load(LOGO_PATH).ok()??;
    let image = cx
        .svg_renderer()
        .render_single_frame(&bytes, logo_factor(pixels))
        .ok()?;
    cx.default_global::<LogoImages>()
        .0
        .insert(pixels, image.clone());
    Some(image)
}

pub fn separator(theme: &Theme, m: &Metrics) -> Div {
    div()
        .w(px(m.toolbar_separator_width))
        .h(px(m.toolbar_separator_height))
        .flex_shrink_0()
        .mx(px(m.toolbar_separator_margin))
        .bg(theme.separator)
}

pub struct ToolbarState {
    pub workspace_name: SharedString,
    /// The workspace menu (a click on the name): where the name's button
    /// was laid out (the menu opens under its left edge), whether the menu
    /// is open (the button then keeps its background), the click, and
    /// "Rename Workspace..."'s field in the name's place while it is open.
    pub name_menu: NameMenu,
    pub branch: Option<SharedString>,
    pub branch_anchor: BranchAnchor,
    pub branch_menu_open: bool,
    pub left_open: bool,
    pub bottom_open: bool,
    pub right_open: bool,
    /// Draw the caption buttons and make the bar the window's drag area.
    pub caption: Caption,
    /// macOS: leave room for the traffic lights (drawn by the system) and
    /// drag the window from the bar. False in full screen, where the system
    /// hides the lights.
    pub traffic_lights: bool,
    pub maximized: bool,
    /// Shortcut hints for the toggles' tooltips, as Fleet spells them.
    pub toggle_hints: [Option<SharedString>; 3],
    /// Unread notifications: Fleet's count badge on the bell (M10 forms).
    pub unread_notifications: usize,
    /// "Mute All Notifications": the bell is crossed out (M10 forms).
    pub notifications_muted: bool,
    /// The Notifications popup is open: Fleet shows no tooltip on the bell
    /// then, though the pointer stays on it (M10 merged-tree pass, `dialogs`).
    pub notifications_open: bool,
    /// M7: the lightning button's state, and whether its card is open
    /// (the button then fills with the state's colour).
    pub smart: SmartIndicator,
    pub smart_card_open: bool,
    /// Where the gear was laid out (its menu's right edge is the gear's),
    /// and whether that menu is open (no tooltip then).
    pub settings_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<Pixels>>>,
    pub settings_menu_open: bool,
    /// The main menu is open: Fleet keeps the ☰ button's hover wash on its
    /// 28 px box while it is (`#1E1E1E`, 36-64 x 4-32; the menu lane on
    /// Linux). The gear's record has its wash under the pointer only, and
    /// its open state was not looked at.
    pub main_menu_open: bool,
}

/// The workspace name's button and its menu (`workspace/workspace_menu.rs`).
pub struct NameMenu {
    pub bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<Pixels>>>,
    pub open: bool,
    pub rename: Option<gpui::Entity<crate::input::TextInput>>,
    #[allow(clippy::type_complexity)] // a click's callback
    pub on_click: std::rc::Rc<dyn Fn(&mut Window, &mut App)>,
}

/// Where the branch menu opens, independent of the pointer or key used.
/// A narrow toolbar can hide the tag entirely.
#[derive(Clone, Default)]
pub struct BranchAnchor(std::rc::Rc<std::cell::Cell<Option<Pixels>>>);

impl BranchAnchor {
    fn marker(&self, pad: f32) -> impl IntoElement {
        let left = self.0.clone();
        gpui::canvas(
            move |b, _, _| left.set(Some(b.origin.x - px(pad))),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    pub fn position(&self, window: &Window, cx: &App) -> Point<Pixels> {
        let x = self
            .0
            .get()
            .unwrap_or_else(|| window.viewport_size().width / 2.);
        if Skin::current(cx) == Skin::Tui {
            // TUI menus round down to whole cells. Use the first cell's
            // centre so snapping the marker to pixels can't lose a column.
            let cell = skin::Cell::current(cx);
            gpui::point(x + px(cell.w / 2.), tui_height(window, cx))
        } else {
            let m = cx.global::<Metrics>();
            gpui::point(x, px(m.toolbar_height + m.branch_menu_gap))
        }
    }
}

/// A toolbar button with a popup of its own under it: the main menu, Goto's
/// Tools and Everything, the branch menu, the Smart Mode card, Run & Debug.
/// (The bell is none of them: its popup stays through a press on the bell,
/// and the click's `notifications/toggle` closes it.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    MainMenu,
    Tools,
    Branch,
    SmartMode,
    Run,
    Search,
    /// The workspace name (the workspace menu).
    WorkspaceName,
    /// The gear (the settings menu).
    Settings,
}

/// The button whose popup was open when the last mouse press came down, as
/// the workspace saw it before anything heard the press. Every such popup
/// closes on a press outside it, the press on its own button included, so
/// the click that press ends must not open it again: Fleet's buttons close
/// their popup on a second click.
#[derive(Clone, Copy, Default)]
pub struct PressedOver(pub Option<Button>);

impl gpui::Global for PressedOver {}

/// Whether a click on `button` opens its popup: not when the click's own
/// press has just closed it.
pub fn click_opens(pressed_over: Option<Button>, button: Button) -> bool {
    pressed_over != Some(button)
}

fn may_open(button: Button, cx: &App) -> bool {
    click_opens(cx.try_global::<PressedOver>().and_then(|p| p.0), button)
}

/// What the lightning button shows (thirteenth pass): the icon in the
/// state's colour (the primary icon colour off, `smartMode.background.enabled`
/// on or starting, `smartMode.background.error` when a server failed), and
/// while its card is open the button filled with that colour under a bright
/// icon. The tooltip reads "Smart Mode".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartIndicator {
    Off,
    Starting,
    On,
    Error,
}

/// Windows' own close-button hover colour (not a theme key: the system's).
fn caption_close_hover() -> Hsla {
    Rgba {
        r: 0xC4 as f32 / 255.,
        g: 0x2B as f32 / 255.,
        b: 0x1C as f32 / 255.,
        a: 1.,
    }
    .into()
}

fn caption_button(
    id: &'static str,
    icon_path: &str,
    area: WindowControlArea,
    caption: Caption,
    theme: &Theme,
    m: &Metrics,
) -> Stateful<Div> {
    let close = matches!(area, WindowControlArea::Close);
    if caption == Caption::Linux {
        // Fleet's form on Linux: a round button filled grey, the glyph
        // white (`docs/fleet-probe.md`, "The Linux caption"). The greys and
        // the glyph's size are estimates.
        let fill = theme.icon_primary.opacity(0.3);
        let hover = if close {
            caption_close_hover()
        } else {
            theme.icon_primary.opacity(0.45)
        };
        return div()
            .id(id)
            .size(px(crate::theme::metrics::LINUX_CAPTION_BUTTON * m.zoom))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(fill)
            // Above the bar's empty part, so a press is the button's.
            .occlude()
            .hover(|s| s.bg(hover))
            .active(|s| s.bg(hover.opacity(0.8)))
            .on_click(move |_, window, cx| caption_clicked(area, window, cx))
            .child(icon(
                icon_path,
                crate::theme::metrics::LINUX_CAPTION_GLYPH * m.zoom,
                gpui::white(),
            ));
    }
    let hover_bg = if close {
        caption_close_hover()
    } else {
        theme.ghost_hovered
    };
    let hover_fg = if close {
        gpui::white()
    } else {
        theme.icon_primary
    };
    div()
        .id(id)
        .group(id)
        .w(px(m.caption_button_width))
        .h_full()
        .flex_shrink_0()
        .flex()
        .pt(px((crate::theme::metrics::TOOLBAR_HEIGHT
            - m.caption_glyph)
            / 2.))
        .justify_center()
        .occlude()
        .hover(|s| s.bg(hover_bg))
        .active(|s| s.bg(hover_bg.opacity(0.8)))
        .window_control_area(area)
        .child(
            icon(icon_path, m.caption_glyph, theme.icon_primary)
                .group_hover(id, move |s| s.text_color(hover_fg)),
        )
}

/// Which caption the bar draws: the buttons at its right end and what makes
/// it the window's drag area.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Caption {
    /// The system decorates the window (or, on macOS, draws its lights).
    None,
    /// Windows: the buttons and the drag area are `WindowControlArea`s the
    /// system hit-tests.
    Windows,
    /// Linux with client-side decorations: Fleet's three round buttons,
    /// clicked like any button; the bar's empty part moves the window.
    Linux,
}

impl Caption {
    /// The caption this window's bar draws now. On Linux only once the
    /// compositor has agreed to client-side decorations.
    pub fn of(window: &Window) -> Self {
        if cfg!(windows) {
            Caption::Windows
        } else if crate::window_frame::client_decorated(window) {
            Caption::Linux
        } else {
            Caption::None
        }
    }

    /// The caption a window about to open is expected to get, for its least
    /// width: on X11 the answer comes only with the window, so none.
    fn at_open(cx: &App) -> Self {
        if cfg!(windows) {
            Caption::Windows
        } else if cfg!(target_os = "linux") && cx.compositor_name() == "Wayland" {
            Caption::Linux
        } else {
            Caption::None
        }
    }

    pub fn shown(self) -> bool {
        self != Caption::None
    }
}

/// A click on one of Linux's caption buttons. The close goes the way of the
/// system's close button: the window's root answers `CaptionClose`.
fn caption_clicked(area: WindowControlArea, window: &mut Window, cx: &mut App) {
    match area {
        WindowControlArea::Min => window.minimize_window(),
        WindowControlArea::Max => window.zoom_window(),
        WindowControlArea::Close => window.dispatch_action(Box::new(CaptionClose), cx),
        _ => {}
    }
}

/// The box the three caption buttons sit in, at the bar's right end.
fn caption_group(caption: Caption, m: &Metrics) -> Div {
    let group = div().flex().items_center().h_full().gap_0().flex_shrink_0();
    if caption == Caption::Linux {
        group
            .gap(px(crate::theme::metrics::LINUX_CAPTION_GAP * m.zoom))
            .pr(px(crate::theme::metrics::LINUX_CAPTION_END * m.zoom))
    } else {
        group
    }
}

/// What lies between the right group's last button and the caption buttons
/// besides the bar's two gaps.
fn caption_lead(caption: Caption, m: &Metrics) -> f32 {
    if caption == Caption::Linux {
        crate::theme::metrics::LINUX_CAPTION_LEAD * m.zoom - 2. * m.toolbar_gap
    } else if caption == Caption::Windows {
        m.toolbar_settings_gap - 1.5 * m.toolbar_gap
    } else {
        m.toolbar_gap / 2.
    }
}

fn windows_button_layout(m: &Metrics, scale: f32) -> (f32, f32, f32) {
    use crate::theme::metrics::TOOLBAR_BUTTON;
    let height = (TOOLBAR_BUTTON * m.zoom * scale).round() / scale;
    (
        height,
        center_remainder(m.toolbar_height, height, scale),
        center_remainder(height, m.icon_size, scale),
    )
}

fn windows_separator_margins(m: &Metrics, scale: f32) -> (f32, f32) {
    let total = (2. * m.toolbar_separator_margin * scale).round();
    let left = (total / 2.).floor();
    (left / scale, (total - left) / scale)
}

fn windows_toolbar(mut m: Metrics, scale: f32) -> Metrics {
    use crate::theme::metrics::{CAPTION_BUTTON_WIDTH, CAPTION_GLYPH};
    let snap = |value: f32| (value * scale).round() / scale;
    let pitch = snap(m.toolbar_button + m.toolbar_gap);
    let logo_left =
        snap(m.toolbar_pad_x + (m.toolbar_button - m.logo_size - m.logo_inset_right) / 2.);
    let separator_inset = snap(m.toolbar_separator_margin + m.toolbar_gap / 2.);
    m.control_border = m.windows_control_border(scale);
    m.caption_button_width = snap(CAPTION_BUTTON_WIDTH);
    m.caption_glyph = snap(CAPTION_GLYPH);
    m.toolbar_gap = snap(m.toolbar_gap);
    m.toolbar_button = pitch - m.toolbar_gap;
    m.toolbar_settings_gap = snap(m.toolbar_settings_gap);
    m.toolbar_separator_margin = separator_inset - m.toolbar_gap / 2.;
    m.toolbar_separator_height = snap(m.toolbar_separator_height);
    m.toolbar_separator_width = snap(m.toolbar_separator_width * m.zoom).max(1. / scale);
    m.workspace_name_pad = snap(m.workspace_name_pad);
    m.icon_size = snap(m.icon_size);
    m.logo_size = snap(m.logo_size);
    let shift = (m.logo_inset_right * scale / 2.).ceil() / scale;
    let inset = ((m.toolbar_button - m.icon_size) * scale).round() / 2.;
    m.toolbar_pad_x = logo_left + shift - inset.ceil() / scale;
    m.logo_inset_right = m.toolbar_button - m.logo_size - 2. * (logo_left - m.toolbar_pad_x);
    m.title_branch_icon_gap = snap(m.title_branch_icon_gap);
    m.title_branch_gap = m.title_branch_icon_gap;
    m
}

/// The caption buttons' width with what follows them to the window's edge.
fn caption_width(caption: Caption, m: &Metrics) -> f32 {
    use crate::theme::metrics::{LINUX_CAPTION_BUTTON, LINUX_CAPTION_END, LINUX_CAPTION_GAP};
    match caption {
        Caption::None => 0.,
        Caption::Windows => 3. * m.caption_button_width,
        Caption::Linux => {
            (3. * LINUX_CAPTION_BUTTON + 2. * LINUX_CAPTION_GAP + LINUX_CAPTION_END) * m.zoom
        }
    }
}

/// How far the pointer travels with the button down before the window moves
/// (an estimate). A hand that shakes less than this still double clicks.
const MOVE_SLOP: f32 = 3.;

/// What the mouse has done on the bar's empty part, one per window.
///
/// gpui reports no event when a window loses the mouse capture. If that
/// happens without a release or a loss of focus, the press is still held
/// until the next press, release, or movement that has no left button or
/// comes during another drag, or until the bar stops being the title bar.
/// Before then, a movement that says the left button is down and is at least
/// `MOVE_SLOP` (3 px, an estimate) from the press can still move the window.
#[derive(Default)]
struct EmptyPress {
    /// The press being held, if it began on the empty part.
    held: Option<HeldPress>,
    /// The last press was a click on the empty part, so the next one there
    /// may complete a double click.
    clicked: bool,
    /// `clicked` as it was when the press being dispatched came.
    follows_click: bool,
}

struct HeldPress {
    at: Point<Pixels>,
    second_click: bool,
}

impl HeldPress {
    fn left_by(&self, at: Point<Pixels>) -> bool {
        let moved = at - self.at;
        f32::from(moved.x).hypot(f32::from(moved.y)) >= MOVE_SLOP
    }
}

impl EmptyPress {
    /// Any button went down anywhere in the window. An earlier press is over,
    /// even if its release never came. This includes the right button: macOS
    /// presses with ctrl held arrive as right presses, but their drags say
    /// the left button is down.
    fn pressed_anywhere(&mut self) {
        self.held = None;
        self.follows_click = std::mem::take(&mut self.clicked);
    }

    /// That press (`pressed_anywhere` ran first) reached the empty part.
    fn pressed_empty(&mut self, button: MouseButton, at: Point<Pixels>, click_count: usize) {
        if button == MouseButton::Left {
            self.held = Some(HeldPress {
                at,
                second_click: click_count == 2 && self.follows_click,
            });
        }
    }

    /// Whether this movement starts the window move: once per press. One
    /// without the left button, or with something else being dragged (a file
    /// from another program counts as a left drag), ends the press.
    fn moved(&mut self, at: Point<Pixels>, button: Option<MouseButton>, other_drag: bool) -> bool {
        if button != Some(MouseButton::Left) || other_drag {
            self.held = None;
            return false;
        }
        self.held.take_if(|held| held.left_by(at)).is_some()
    }

    /// Whether this release completes a double click. Any button's release
    /// ends the press: with ctrl held, macOS reports the left one's as the
    /// right one's.
    fn released(&mut self, button: MouseButton, at: Point<Pixels>, on_empty: bool) -> bool {
        let Some(held) = self.held.take() else {
            return false;
        };
        let click = button == MouseButton::Left && on_empty && !held.left_by(at);
        self.clicked = click && !held.second_click;
        click && held.second_click
    }

    /// The window lost the focus: the release may never come.
    fn interrupted(&mut self) {
        *self = Self::default();
    }
}

/// The bar's empty part where the bar is macOS's title bar: a drag moves the
/// window, a double click does what the system is set to do. It fills the bar
/// and goes behind everything else in it. What can be clicked occludes it.
fn empty_part(window: &mut Window, cx: &mut App) -> AnyElement {
    // Kept with the window's elements, so each window has its own, and it is
    // gone when the bar stops being the title bar (full screen).
    let press = window.use_keyed_state("toolbar-empty-press", cx, |window, cx| {
        cx.observe_window_activation(window, |press: &mut EmptyPress, window, _| {
            if !window.is_window_active() {
                press.interrupted();
            }
        })
        .detach();
        EmptyPress::default()
    });
    gpui::canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            // The capture phase sees every event in the window, wherever it
            // lands. A press counts only in the bubble phase, after what is
            // in front has had the chance to take it.
            window.on_mouse_event({
                let (press, hitbox) = (press.clone(), hitbox.clone());
                move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        press.update(cx, |press, _| press.pressed_anywhere());
                    } else if hitbox.is_hovered(window) {
                        press.update(cx, |press, _| {
                            press.pressed_empty(e.button, e.position, e.click_count)
                        });
                        // Linux: the compositor's menu for the window.
                        if cfg!(target_os = "linux") && e.button == MouseButton::Right {
                            window.show_window_menu(e.position);
                        }
                    }
                }
            });
            window.on_mouse_event({
                let press = press.clone();
                move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let other_drag = cx.has_active_drag();
                    if press.update(cx, |press, _| {
                        press.moved(e.position, e.pressed_button, other_drag)
                    }) {
                        window.start_window_move();
                    }
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let on_empty = hitbox.is_hovered(window);
                if press.update(cx, |press, _| {
                    press.released(e.button, e.position, on_empty)
                }) {
                    if cfg!(target_os = "macos") {
                        window.titlebar_double_click();
                    } else {
                        window.zoom_window();
                    }
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// Renders the bar; the toggles call back through `on_toggle(index)`
/// with 0, 1, 2 for the left, bottom and right panel.
pub fn render(
    state: ToolbarState,
    theme: &Theme,
    m: &Metrics,
    on_toggle: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    on_branch: impl Fn(&mut Window, &mut App) + Clone + 'static,
    on_smart: impl Fn(Point<Pixels>, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let theme = theme.clone();
    let m = *m;
    skin::with_window(move |window, cx| {
        state.branch_anchor.0.set(None);
        let empty = (state.traffic_lights || state.caption == Caption::Linux)
            .then(|| empty_part(window, cx));
        if Skin::current(cx) == Skin::Tui {
            let cell = skin::Cell::current(cx);
            render_tui(
                state, &theme, &m, cell, window, empty, on_toggle, on_branch, on_smart,
            )
            .into_any_element()
        } else {
            let m = if state.caption == Caption::Windows {
                windows_toolbar(m, window.scale_factor())
            } else {
                m
            };
            render_fleet(
                state, &theme, &m, window, cx, empty, on_toggle, on_branch, on_smart,
            )
            .into_any_element()
        }
    })
}

/// The workspace name as a button opening the workspace menu (Fleet,
/// `docs/fleet-probe.md` "Workspace menu"): a ghost button whose pad hangs
/// outside the measured name, so the title keeps its place; while the menu
/// is open it keeps its hovered background. "Rename Workspace..." puts a
/// field with the name selected in its place, `TITLE_NAME_MAX_WIDTH` wide.
/// `width` is the name's ink as `fit_title` gave it: the name truncates
/// with an ellipsis within it, and the field is at most that wide.
fn name_button(state: &ToolbarState, theme: &Theme, m: &Metrics, width: f32) -> AnyElement {
    let menu = &state.name_menu;
    if let Some(input) = menu.rename.clone() {
        return div()
            .id("workspace-name-field")
            .occlude()
            .w(px(m.title_name_max_width.min(width)))
            .h(px(m.toolbar_button))
            .child(input)
            .into_any_element();
    }
    let bounds = menu.bounds.clone();
    let on_click = menu.on_click.clone();
    let pad = metrics_name_pad(m);
    div()
        .id("workspace-name")
        // Above the toolbar's drag area, as the buttons are.
        .occlude()
        .relative()
        .max_w(px(m.title_name_max_width.min(width) + 2. * pad))
        .h(px(m.toolbar_button))
        .mx(px(-pad))
        .px(px(pad))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(px(4. * m.zoom))
        .cursor_pointer()
        .when(menu.open, |d| d.bg(theme.ghost_hovered))
        .hover(|s| s.bg(theme.ghost_hovered))
        .on_click(move |_, window, cx| {
            if may_open(Button::WorkspaceName, cx) {
                on_click(window, cx)
            }
        })
        // A box that may be narrower than the text, so the label ends in
        // "…" instead of being cut (`label.rs`).
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .child(crate::label::fitted(state.workspace_name.clone())),
        )
        .child(
            gpui::canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .into_any_element()
}

/// The name button's pad on each side (the workspace menu pass: the
/// pressed background 6 px either side of the name's ink, an estimate
/// within a device pixel).
fn metrics_name_pad(m: &Metrics) -> f32 {
    m.workspace_name_pad
}

/// Where the Fleet bar's left group ends, from the window's left edge: the
/// bar's left pad (or the traffic lights), the logo and the main menu (not
/// on macOS), the three panel toggles, the separator with its margins,
/// Tools and Collaborate, with the bar's gap between each two. The groups'
/// boxes never shrink, so this is where they are whatever the window's width.
#[cfg(test)]
fn left_group_end(m: &Metrics, mac: bool, traffic_lights: bool) -> f32 {
    let pad = if traffic_lights {
        crate::theme::metrics::TRAFFIC_LIGHTS_WIDTH
    } else {
        m.toolbar_pad_x
    };
    let buttons = if mac { 5. } else { 7. };
    let separator = m.toolbar_separator_width + 2. * m.toolbar_separator_margin;
    // Each of the buttons and the separator but the last is followed by a gap.
    pad + buttons * m.toolbar_button + separator + buttons * m.toolbar_gap
}

/// An item of the left group, for `left_fit`: a button, which gives way
/// down to its icon, or the separator, which never ends the group.
#[derive(Clone, Copy, Debug, PartialEq)]
enum LeftItem {
    Button,
    Separator,
}

/// How the left group gives way to a window too narrow for both groups,
/// as Fleet's does (measured, `metrics::TOOLBAR_GROUPS_GAP`): while the room
/// between the groups (box to box) is at least `keep` nothing moves; below
/// it the last button and the room shrink together, half each, the button
/// pressed in by up to `give` (its box down to its icon, the icon moving
/// left with its box's right edge); past that the button goes and the one
/// before it takes its place, a separator going with the button after it.
/// `widths` are the items' boxes, `gap` between each two, from `start`
/// (the bar's left pad); `right_start` is where the right group begins.
/// The first `stay` items (the logo, the main menu and the panel toggles)
/// never go and are never pressed in. Returns how many items show and how far the last is pressed in.
fn left_fit(
    items: &[(LeftItem, f32)],
    start: f32,
    gap: f32,
    right_start: f32,
    keep: f32,
    give: f32,
    stay: usize,
) -> (usize, f32) {
    let stay = stay.min(items.len());
    let press_at = |n: usize| {
        let end =
            start + items[..n].iter().map(|i| i.1).sum::<f32>() + n.saturating_sub(1) as f32 * gap;
        ((keep - (right_start - end)) / 2.).max(0.)
    };
    for n in (stay + 1..=items.len()).rev() {
        if items[n - 1].0 == LeftItem::Separator {
            continue;
        }
        let press = press_at(n);
        if press <= give {
            return (n, press);
        }
    }
    // The first `stay` never go and are never pressed in (WEEP's own, the
    // owner's ask: Fleet presses the right panel's toggle in too); past
    // them the left group is cut, the right group always whole.
    (stay, 0.)
}

/// Past the window's least width, whole buttons keep giving way, one at a
/// time: the left group's from its end down to `left.1` (the logo and the
/// main menu stay), then the right group's from its start, its last
/// (Settings) always staying. Only a zoom raised after the window opened
/// gets here, as gpui sets a window's least size only when it opens (the
/// owner's order, 2026-12-10). `left` is the left buttons shown and the
/// least of them, `right` the right group's buttons, `right_end` what
/// follows them (`right_group_width`).
/// Returns the left buttons shown and how many of the right group's are
/// left out from its start.
fn squeeze(
    window_w: f32,
    start: f32,
    button: f32,
    gap: f32,
    left: (usize, usize),
    right: usize,
    right_end: f32,
) -> (usize, usize) {
    let row = |k: usize| match k {
        0 => 0.,
        k => k as f32 * button + (k - 1) as f32 * gap,
    };
    let width = |n: usize, out: usize| start + row(n) + gap + row(right - out) + right_end;
    let (mut n, mut out) = (left.0, 0);
    while width(n, out) > window_w + 0.01 {
        if n > left.1 {
            n -= 1;
        } else if out + 1 < right {
            out += 1;
        } else {
            break;
        }
    }
    (n, out)
}

/// The window's least width: the left group's buttons that always show,
/// the bar's gap and the right group whole, at the zoom and on the platform
/// a window opens with (gpui sets a window's least size only then), and
/// never under Fleet's 352 (`metrics::WINDOW_MIN_WIDTH`).
pub fn least_window_width(m: &Metrics, cx: &App) -> f32 {
    let caption = Caption::at_open(cx);
    if caption == Caption::Windows {
        least_width(&windows_toolbar(*m, 1.), caption)
    } else {
        least_width(m, caption)
    }
}

fn least_width(m: &Metrics, caption: Caption) -> f32 {
    let mac = cfg!(target_os = "macos");
    let start = if mac {
        crate::theme::metrics::TRAFFIC_LIGHTS_WIDTH
    } else {
        m.toolbar_pad_x
    };
    // The logo, the main menu (not on macOS) and the three panel toggles.
    let kept = if mac { 3. } else { 5. };
    let left = start + kept * m.toolbar_button + (kept - 1.) * m.toolbar_gap;
    let toolbar = left + m.toolbar_gap + right_group_width(m, caption);
    toolbar.max(crate::theme::metrics::WINDOW_MIN_WIDTH).ceil()
}

/// How far the right group reaches in from the window's right edge: Smart
/// Mode, Run & Debug, Search, the bell and Settings with the bar's gap
/// between each two, then the bar's right pad, or on Windows a gap, the
/// pad's spacer, a gap and the three caption buttons.
fn right_group_width(m: &Metrics, caption: Caption) -> f32 {
    let mut buttons = 5. * m.toolbar_button + 4. * m.toolbar_gap;
    if caption == Caption::Windows {
        buttons += m.toolbar_settings_gap - m.toolbar_gap;
    }
    let end = if caption.shown() {
        2. * m.toolbar_gap + caption_lead(caption, m) + caption_width(caption, m)
    } else {
        m.toolbar_pad_x
    };
    buttons + end
}

/// The room the title's ink has, centred on the window: twice the lesser of
/// its distances from the window's centre to the left group's end and to
/// the right group's start, less `clearance` before each group and the name
/// button's `pad` hanging out at either end (its hovered background). Never
/// below zero.
fn title_room(window_w: f32, left_end: f32, right_width: f32, clearance: f32, pad: f32) -> f32 {
    let centre = window_w / 2.;
    let half = (centre - left_end).min(window_w - right_width - centre) - clearance - pad;
    (2. * half).max(0.)
}

/// What of the title is drawn in its room: the width the workspace name's
/// ink gets, and the branch label's, or `None` when the branch tag is left
/// out.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TitleFit {
    name: f32,
    branch: Option<f32>,
}

fn windows_title_area(width: f32, m: &Metrics) -> (f32, f32) {
    let pitch = m.toolbar_button + m.toolbar_gap;
    let controls = caption_width(Caption::Windows, m);
    let offset = (2. * pitch - controls / 2.).ceil();
    let reserve = 9. * pitch + (m.toolbar_gap - m.control_border) / 2.;
    (offset, (width - controls - 2. * reserve).max(0.))
}

fn windows_branch_title(
    room: f32,
    (name, least): (f32, f32),
    branch: f32,
    ellipsis: f32,
    m: &Metrics,
) -> Option<TitleFit> {
    let slot = room / 2.;
    let width = (slot - m.title_branch_gap + m.control_border / 2.).max(0.);
    let button = (slot - m.icon_size + m.control_border)
        .floor()
        .max(m.toolbar_button + m.toolbar_gap);
    let label = if width >= ellipsis {
        (button - 2. * m.workspace_name_pad).min((width - m.icon_size).max(ellipsis))
    } else {
        0.
    };
    (room > 0.).then(|| TitleFit {
        name: if width >= least.min(name) {
            name.min(width)
        } else {
            0.
        },
        branch: Some(branch.min(label)),
    })
}

/// How the title gives way as its `room` shrinks. `name` and `branch` are
/// a text's full width and its least (its first character and "…");
/// `tag_rest` is what the branch tag takes besides its label (the gap
/// before it, the icon and the gap after the icon). The workspace name
/// truncates first, down to its least; then the branch label truncates,
/// down to its least; then the tag is left out and the name takes the
/// whole room, truncating again down to its least; below that nothing is
/// drawn (`None`).
fn fit_title(
    room: f32,
    name: (f32, f32),
    branch: Option<(f32, f32)>,
    tag_rest: f32,
) -> Option<TitleFit> {
    let (name, name_least) = (name.0, name.1.min(name.0));
    if let Some((label, label_least)) = branch {
        let label_least = label_least.min(label);
        let tag = tag_rest + label;
        if room >= name_least + tag {
            return Some(TitleFit {
                name: name.min(room - tag),
                branch: Some(label),
            });
        }
        if room >= name_least + tag_rest + label_least {
            return Some(TitleFit {
                name: name_least,
                branch: Some(room - name_least - tag_rest),
            });
        }
    }
    (room >= name_least).then(|| TitleFit {
        name: name.min(room),
        branch: None,
    })
}

/// `text`'s full width and the least it keeps truncated: its first character
/// and "…", with `label::fitted`'s pixel of slack, since gpui's truncator
/// adds up single advances where the shaped line kerns.
fn text_widths(window: &Window, theme: &Theme, text: &str) -> (f32, f32) {
    let full = theme.ui_text_width(text, window).ceil();
    let mut chars = text.chars();
    let least = match (chars.next(), chars.next()) {
        (Some(first), Some(_)) => theme.ui_text_width(&format!("{first}…"), window).ceil() + 1.,
        _ => full,
    };
    (full, least)
}

/// The branch tag after the name: Fleet's tooltip "Current Branch: main",
/// and a click opens the branch menu (ninth pass). Its label truncates
/// within `label_width` once the name is down to its least (`fit_title`).
fn branch_tag(
    branch: SharedString,
    label_width: f32,
    state: &ToolbarState,
    theme: &Theme,
    m: &Metrics,
    on_branch: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let pad = metrics_name_pad(m);
    let separate = state.caption == Caption::Windows && label_width > 0.;
    let open = state.branch_menu_open;
    let label = div()
        .relative()
        .max_w(px(label_width))
        .min_w_0()
        .overflow_hidden()
        .when(label_width > 0., |d| {
            let text = crate::label::fitted(branch.clone());
            d.child(if separate { text.branch() } else { text })
        })
        .child(state.branch_anchor.marker(pad));
    div()
        .id("branch-tag")
        .group("branch-tag")
        // Above the toolbar's drag area, as the buttons are.
        .occlude()
        .flex()
        .items_center()
        .h(px(m.toolbar_button))
        .ml(px(m.title_branch_gap - pad))
        .mr(px(-pad))
        .px(px(pad))
        .rounded(px(4. * m.zoom))
        .cursor_pointer()
        .when(!separate, |d| {
            d.when(open, |d| d.bg(theme.ghost_hovered))
                .hover(|s| s.bg(theme.ghost_hovered))
        })
        .tooltip(Tooltip::text(format!("Current Branch: {branch}")))
        .on_click(move |_, window, cx| {
            if may_open(Button::Branch, cx) {
                on_branch(window, cx)
            }
        })
        .child(icon("weep/switch-branch", m.icon_size, theme.icon_primary))
        .child(
            div()
                .ml(px(m.title_branch_icon_gap))
                .when(separate, |d| {
                    let minimum = m.toolbar_button + m.toolbar_gap;
                    let outset = pad.max((minimum - label_width) / 2.);
                    d.h_full()
                        .flex()
                        .items_center()
                        .min_w(px(minimum))
                        .ml(px(m.title_branch_icon_gap - outset))
                        .mr(px(-outset))
                        .px(px(pad))
                        .rounded(px(4. * m.zoom))
                        .when(open, |d| d.bg(theme.ghost_hovered))
                        .group_hover("branch-tag", |s| s.bg(theme.ghost_hovered))
                })
                .child(label),
        )
}

/// Fleet's bar (the reference).
#[allow(clippy::too_many_arguments)]
fn render_fleet(
    state: ToolbarState,
    theme: &Theme,
    m: &Metrics,
    window: &Window,
    cx: &mut App,
    empty: Option<AnyElement>,
    on_toggle: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    on_branch: impl Fn(&mut Window, &mut App) + Clone + 'static,
    on_smart: impl Fn(Point<Pixels>, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let scale = window.scale_factor();
    let layout = (state.caption == Caption::Windows).then(|| windows_button_layout(m, scale));
    let place = |b: Stateful<Div>| {
        b.when_some(layout, |b, (height, margin, pad)| {
            b.h(px(height))
                .mt(px(margin))
                .pt(px(pad))
                .pl(px(center_remainder(m.toolbar_button, m.icon_size, scale)))
        })
    };
    let button = |id: &'static str, path: &str| place(icon_button(id, path, theme, m));
    // Fleet stripes the panel's band in the toggle while that panel shows,
    // whether it is empty or focused; a closed panel's band is plain.
    let panels_open = [state.left_open, state.bottom_open, state.right_open];
    let toggle = |ix: usize, path: &str, label: &'static str| {
        let f = on_toggle.clone();
        let hint = state.toggle_hints[ix].clone();
        let path = if panels_open[ix] {
            format!("{path}-open")
        } else {
            path.to_string()
        };
        icon_button(("panel-toggle", ix), &path, theme, m)
            .map(place)
            .map(|b| match hint {
                Some(h) => b.tooltip(Tooltip::with_detail(label, h)),
                None => b.tooltip(Tooltip::text(label)),
            })
            .on_click(move |_, window, cx| f(ix, window, cx))
    };
    let name_color: Hsla = theme.text_primary;
    // Fleet on macOS has neither the logo nor the main menu button: the
    // panel toggles follow the traffic lights (fourteenth pass).
    let mac = cfg!(target_os = "macos");
    let pad = metrics_name_pad(m);
    let window_w = f32::from(window.viewport_size().width);
    let start = if state.traffic_lights {
        crate::theme::metrics::TRAFFIC_LIGHTS_WIDTH
    } else {
        m.toolbar_pad_x
    };
    // The left group: the logo and the main menu (not on macOS), the panel
    // toggles, the separator, Tools and Collaborate; it gives way from its
    // end when the window is too narrow (`left_fit`).
    let separator_w = m.toolbar_separator_width + 2. * m.toolbar_separator_margin;
    let mut left: Vec<(LeftItem, AnyElement)> = Vec::new();
    if !mac {
        left.push((LeftItem::Button, logo(m, window, cx).into_any_element()));
        left.push((
            LeftItem::Button,
            button("menu", "weep/menu")
                .when(state.main_menu_open, |b| b.bg(theme.ghost_hovered))
                .tooltip(Tooltip::text("Main Menu"))
                .on_click(|_, window, cx| {
                    if may_open(Button::MainMenu, cx) {
                        window.dispatch_action(Box::new(ShowMainMenu), cx)
                    }
                })
                .into_any_element(),
        ));
    }
    left.push((
        LeftItem::Button,
        toggle(0, "weep/panel-left", "Toggle Left Panel").into_any_element(),
    ));
    left.push((
        LeftItem::Button,
        toggle(1, "weep/panel-bottom", "Toggle Bottom Panel").into_any_element(),
    ));
    left.push((
        LeftItem::Button,
        toggle(2, "weep/panel-right", "Toggle Right Panel").into_any_element(),
    ));
    let divider = separator(theme, m).when(state.caption == Caption::Windows, |d| {
        let (left, right) = windows_separator_margins(m, scale);
        d.ml(px(left)).mr(px(right)).mt(px(center_remainder(
            m.toolbar_height,
            m.toolbar_separator_height,
            scale,
        )))
    });
    left.push((LeftItem::Separator, divider.into_any_element()));
    left.push((
        LeftItem::Button,
        button("tools", "weep/grid")
            .tooltip(Tooltip::text("Tools"))
            .on_click(|_, window, cx| {
                if may_open(Button::Tools, cx) {
                    window.dispatch_action(Box::new(GotoTool), cx)
                }
            })
            .into_any_element(),
    ));
    left.push((
        LeftItem::Button,
        button("collab", "weep/user-add")
            .tooltip(Tooltip::text("Collaborate"))
            .into_any_element(),
    ));
    let boxes: Vec<(LeftItem, f32)> = left
        .iter()
        .map(|(kind, _)| {
            let w = match kind {
                LeftItem::Button => m.toolbar_button,
                LeftItem::Separator => separator_w,
            };
            (*kind, w)
        })
        .collect();
    let right_start = window_w - right_group_width(m, state.caption);
    // Everything before the separator stays (but see `squeeze`).
    let stay = boxes
        .iter()
        .position(|b| b.0 == LeftItem::Separator)
        .unwrap_or(boxes.len());
    let (shown, press) = left_fit(
        &boxes,
        start,
        m.toolbar_gap,
        right_start,
        m.toolbar_groups_gap,
        m.toolbar_button - m.icon_size,
        stay,
    );
    // Narrower than even those (a zoom raised after the window opened):
    // the toggles go from the end, then the right group from its start.
    let right_buttons = 5;
    let right_end = right_group_width(m, state.caption)
        - right_buttons as f32 * m.toolbar_button
        - (right_buttons - 1) as f32 * m.toolbar_gap;
    let (shown, hidden_right) = if shown <= stay && press == 0. {
        squeeze(
            window_w,
            start,
            m.toolbar_button,
            m.toolbar_gap,
            (shown, if mac { 0 } else { 2 }.min(shown)),
            right_buttons,
            right_end,
        )
    } else {
        (shown, 0)
    };
    let shown = shown.min(boxes.len());
    let left_end = start
        + boxes[..shown].iter().map(|b| b.1).sum::<f32>()
        + shown.saturating_sub(1) as f32 * m.toolbar_gap
        - press;
    let left: Vec<AnyElement> = left
        .into_iter()
        .take(shown)
        .enumerate()
        .map(|(i, (_, element))| {
            if i + 1 == shown && press > 0. {
                // Pressed in: its box ends `press` short, the button inside
                // drawn that far left, over the gap before it. Not as a
                // negative margin: the left box, free to shrink, then came
                // out far narrower than its items and cut them all.
                div()
                    .flex_shrink_0()
                    .w(px(boxes[i].1 - press))
                    .h(px(layout
                        .map_or(m.toolbar_button, |(height, margin, _)| {
                            height + margin
                        })))
                    .child(div().relative().left(px(-press)).child(element))
                    .into_any_element()
            } else {
                element
            }
        })
        .collect();
    let (offset, room) = if state.caption == Caption::Windows {
        windows_title_area(window_w, m)
    } else {
        (
            0.,
            title_room(
                window_w,
                left_end,
                window_w - right_start,
                m.toolbar_gap,
                pad,
            ),
        )
    };
    let tag_rest = m.title_branch_gap + m.icon_size + m.title_branch_icon_gap;
    let widths = |text: &str| text_widths(window, theme, text);
    let label = state.branch.as_deref().map(widths);
    let fit = if state.name_menu.rename.is_some() {
        // The rename field keeps its room before the branch tag does.
        let max = m.title_name_max_width;
        let label = label.filter(|(full, _)| room >= max + tag_rest + full);
        fit_title(room, (max, 0.), label, tag_rest)
    } else {
        let (full, least) = widths(&state.workspace_name);
        let name = full.min(m.title_name_max_width);
        match (state.caption, label) {
            (Caption::Windows, Some((branch, _))) => windows_branch_title(
                room,
                (name, least),
                branch,
                theme.ui_text_width("…", window).ceil(),
                m,
            ),
            _ => fit_title(room, (name, least), label, tag_rest),
        }
    };
    let tag = state
        .branch
        .clone()
        .zip(fit.and_then(|f| f.branch))
        .map(|(branch, label_width)| branch_tag(branch, label_width, &state, theme, m, on_branch));
    let title = fit.map(|fit| {
        div()
            .absolute()
            .left(px(offset))
            .right(px(-offset))
            .top_0()
            .when(state.caption == Caption::Windows, |d| {
                d.pt(px(2. / window.scale_factor()))
            })
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .text_color(name_color)
                    .font(theme.ui_font.clone())
                    .when(fit.name > 0., |d| {
                        d.child(name_button(&state, theme, m, fit.name))
                    })
                    .children(tag),
            )
    });
    div()
        .id("toolbar")
        .h(px(m.toolbar_height))
        .w_full()
        .flex_shrink_0()
        .relative()
        .flex()
        .items_center()
        .pl(px(if state.traffic_lights {
            crate::theme::metrics::TRAFFIC_LIGHTS_WIDTH
        } else {
            m.toolbar_pad_x
        }))
        .when(!state.caption.shown(), |d| d.pr(px(m.toolbar_pad_x)))
        .gap(px(m.toolbar_gap))
        .when(state.caption == Caption::Windows, |d| {
            d.window_control_area(WindowControlArea::Drag)
        })
        .children(empty)
        .children(title)
        // In a box of its own, which is cut before the right group is
        // (a zoom raised past what the window's least width was made for).
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(m.toolbar_gap))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .children(left),
        )
        .when(hidden_right < 1, |d| {
            d.child({
                // The lightning (M7): a click turns Smart Mode on or opens its card.
                let on_smart = on_smart.clone();
                let open = state.smart_card_open;
                let tint = match state.smart {
                    SmartIndicator::Off => theme.icon_primary,
                    SmartIndicator::Starting | SmartIndicator::On => theme.smart_mode_enabled,
                    SmartIndicator::Error => theme.smart_mode_error,
                };
                let fill = match state.smart {
                    SmartIndicator::Off => theme.ghost_pressed,
                    _ => tint,
                };
                div()
                    .id("smart-mode")
                    .size(px(m.toolbar_button))
                    .map(place)
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(m.smart_mode_radius))
                    .cursor_pointer()
                    .occlude()
                    .when(open, |d| d.bg(fill))
                    .when(!open, |d| {
                        d.hover(|s| s.bg(theme.ghost_hovered))
                            .active(|s| s.bg(theme.ghost_pressed))
                    })
                    .tooltip(Tooltip::text("Smart Mode"))
                    .on_click(move |event, window, cx| {
                        if may_open(Button::SmartMode, cx) {
                            on_smart(event.position(), window, cx)
                        }
                    })
                    // Fleet's bolt is filled while Smart Mode is on (M10 pass,
                    // `smart-fleet-main.png`) and an outline while it is off.
                    .child(icon(
                        match state.smart {
                            SmartIndicator::Starting | SmartIndicator::On => {
                                "weep/lightning-filled"
                            }
                            SmartIndicator::Off | SmartIndicator::Error => {
                                "expui/actions/lightning"
                            }
                        },
                        m.icon_size,
                        if open && state.smart != SmartIndicator::Off {
                            theme.text_bright
                        } else {
                            tint
                        },
                    ))
            })
        })
        // Run & Debug: Fleet's outlined triangle, the same while a debug
        // session runs or is stopped (batch 13: the button never changed).
        .when(hidden_right < 2, |d| {
            d.child(
                button("run", "weep/run-outline")
                    .tooltip(Tooltip::text("Run & Debug"))
                    .on_click(|_, window, cx| {
                        if may_open(Button::Run, cx) {
                            window.dispatch_action(Box::new(RunAndDebug), cx)
                        }
                    }),
            )
        })
        .when(hidden_right < 3, |d| {
            d.child(
                button("search", "weep/search")
                    .tooltip(Tooltip::text("Search Everywhere"))
                    .on_click(|_, window, cx| {
                        if may_open(Button::Search, cx) {
                            window.dispatch_action(Box::new(GotoEverything), cx)
                        }
                    }),
            )
        })
        .when(hidden_right < 4, |d| {
            d.child(
                button(
                    "notifications",
                    if state.notifications_muted {
                        "weep/notifications-off"
                    } else {
                        "expui/toolwindows/notifications"
                    },
                )
                .when(!state.notifications_open, |b| {
                    b.tooltip(Tooltip::text("Notifications"))
                })
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleNotifications), cx))
                .relative()
                .when(state.unread_notifications > 0, |b| {
                    b.child(crate::notifications::bell_badge(
                        state.unread_notifications,
                        theme,
                        m,
                    ))
                }),
            )
        })
        .child({
            let bounds = state.settings_bounds.clone();
            button("settings", "expui/general/settings")
                .when(state.caption == Caption::Windows, |b| {
                    b.ml(px(m.toolbar_settings_gap - m.toolbar_gap))
                })
                .when(!state.settings_menu_open, |b| {
                    b.tooltip(Tooltip::text("Settings"))
                })
                .on_click(|_, window, cx| {
                    if may_open(Button::Settings, cx) {
                        window.dispatch_action(Box::new(ShowSettingsMenu), cx)
                    }
                })
                .relative()
                .child(
                    gpui::canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
        })
        .when(state.caption.shown(), |d| {
            d.child(div().w(px(caption_lead(state.caption, m))).flex_shrink_0())
                .child(caption_group(state.caption, m).children([
                    caption_button(
                        "caption-minimize",
                        "weep/caption-minimize",
                        WindowControlArea::Min,
                        state.caption,
                        theme,
                        m,
                    ),
                    caption_button(
                        "caption-maximize",
                        if state.maximized {
                            "weep/caption-restore"
                        } else {
                            "weep/caption-maximize"
                        },
                        WindowControlArea::Max,
                        state.caption,
                        theme,
                        m,
                    ),
                    caption_button(
                        "caption-close",
                        "weep/caption-close",
                        WindowControlArea::Close,
                        state.caption,
                        theme,
                        m,
                    ),
                ]))
        })
}

// ---- the tui skin ------------------------------------------------------------

/// The rows the tui bar takes: one row of cells, or as many as the
/// platform's caption needs (macOS's traffic lights sit in Fleet's 38 px).
pub fn tui_rows(cell: skin::Cell, traffic_lights: bool, caption: bool) -> usize {
    let need = if traffic_lights {
        crate::theme::metrics::TOOLBAR_HEIGHT
    } else if caption {
        28.
    } else {
        0.
    };
    ((need / cell.h).ceil() as usize).max(1)
}

/// The tui bar's height in pixels for this window (the main menu and the
/// Notifications popup open under it).
pub fn tui_height(window: &Window, cx: &App) -> Pixels {
    let cell = skin::Cell::current(cx);
    let lights = cfg!(target_os = "macos") && !window.is_fullscreen();
    cell.rows(tui_rows(cell, lights, cfg!(windows)))
}

/// A mark of `cols` cells that a hover fills, above the caption's drag area.
fn tui_cell_button(
    id: impl Into<ElementId>,
    cols: usize,
    cell: skin::Cell,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .w(cell.cols(cols))
        .h(px(cell.h))
        .flex_shrink_0()
        .flex()
        .whitespace_nowrap()
        .cursor_pointer()
        .occlude()
        .hover(|s| s.bg(theme.list_bg_hovered))
}

/// The box a pictogram is drawn in: the cells' width, a capital's height
/// centred on the row.
fn glyph_box(bounds: gpui::Bounds<Pixels>, cell: skin::Cell) -> (f32, f32, f32, f32) {
    let x = f32::from(bounds.origin.x);
    let w = f32::from(bounds.size.width);
    let mid = f32::from(bounds.origin.y) + cell.h / 2.;
    let half = cell.font_size * 0.36;
    (x, mid - half, w, 2. * half)
}

/// A pictogram's line: about a glyph's stem, on device pixels.
fn pen(window: &Window, cell: skin::Cell) -> f32 {
    skin::snap(window, cell.font_size / 11.).max(1. / window.scale_factor())
}

fn line(window: &mut Window, from: (f32, f32), to: (f32, f32), width: f32, color: Hsla) {
    let mut path = gpui::PathBuilder::stroke(px(width));
    path.move_to(gpui::point(px(from.0), px(from.1)));
    path.line_to(gpui::point(px(to.0), px(to.1)));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn dot(window: &mut Window, at: (f32, f32), r: f32, color: Hsla) {
    window.paint_quad(gpui::quad(
        gpui::Bounds::new(
            gpui::point(px(at.0 - r), px(at.1 - r)),
            gpui::size(px(2. * r), px(2. * r)),
        ),
        px(r),
        color,
        px(0.),
        gpui::transparent_black(),
        gpui::BorderStyle::Solid,
    ));
}

/// A panel toggle's two cells: the window as a box, the panel's part
/// (0 left, 1 bottom, 2 right) filled while it shows, else only its edge.
fn paint_toggle(which: usize, open: bool, cell: skin::Cell, color: Hsla) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let t = pen(window, cell);
            let (x, y, w, h) = glyph_box(bounds, cell);
            let inset = skin::snap(window, cell.w * 0.3);
            let (x, w) = (
                skin::snap(window, x + inset),
                skin::snap(window, w - 2. * inset),
            );
            let (y, h) = (skin::snap(window, y), skin::snap(window, h));
            let outline = gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h)));
            window.paint_quad(gpui::quad(
                outline,
                px(t * 1.5),
                gpui::transparent_black(),
                px(t),
                color,
                gpui::BorderStyle::Solid,
            ));
            let part = match which {
                0 => (x, y, skin::snap(window, w * 0.38), h),
                1 => {
                    let ph = skin::snap(window, h * 0.42);
                    (x, y + h - ph, w, ph)
                }
                _ => {
                    let pw = skin::snap(window, w * 0.38);
                    (x + w - pw, y, pw, h)
                }
            };
            let (px0, py0, pw, ph) = part;
            if open {
                window.paint_quad(gpui::fill(
                    gpui::Bounds::new(gpui::point(px(px0), px(py0)), gpui::size(px(pw), px(ph))),
                    color,
                ));
            } else {
                let edge = match which {
                    0 => (px0 + pw - t, py0, t, ph),
                    1 => (px0, py0, pw, t),
                    _ => (px0, py0, t, ph),
                };
                window.paint_quad(gpui::fill(
                    gpui::Bounds::new(
                        gpui::point(px(edge.0), px(edge.1)),
                        gpui::size(px(edge.2), px(edge.3)),
                    ),
                    color,
                ));
            }
        },
    )
    .w(cell.cols(2))
    .h(px(cell.h))
    .flex_shrink_0()
}

/// The branch mark (the font has no `⎇`): a trunk and a branch leaving it,
/// one cell.
fn paint_branch(cell: skin::Cell, color: Hsla) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let t = pen(window, cell);
            let (x, y, w, h) = glyph_box(bounds, cell);
            let trunk = skin::snap(window, x + w * 0.3);
            let twig = skin::snap(window, x + w * 0.78);
            let r = t * 1.4;
            line(window, (trunk, y + r), (trunk, y + h - r), t, color);
            line(window, (twig, y + h * 0.3), (trunk, y + h * 0.78), t, color);
            dot(window, (trunk, y + r), r, color);
            dot(window, (trunk, y + h - r), r, color);
            dot(window, (twig, y + h * 0.3), r, color);
        },
    )
    .w(px(cell.w))
    .h(px(cell.h))
    .flex_shrink_0()
}

/// Search's mark (the font has no `⌕`): a lens and its handle, one cell.
/// Also the tui skin's search fields' mark (Settings, Goto's folder row).
pub(crate) fn paint_search(cell: skin::Cell, color: Hsla) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let t = pen(window, cell);
            let (x, y, w, h) = glyph_box(bounds, cell);
            let r = (w * 0.34).min(h * 0.34);
            let (cx0, cy0) = (x + w * 0.44, y + h * 0.4);
            window.paint_quad(gpui::quad(
                gpui::Bounds::new(
                    gpui::point(px(cx0 - r), px(cy0 - r)),
                    gpui::size(px(2. * r), px(2. * r)),
                ),
                px(r),
                gpui::transparent_black(),
                px(t),
                color,
                gpui::BorderStyle::Solid,
            ));
            let k = std::f32::consts::FRAC_1_SQRT_2 * r;
            line(
                window,
                (cx0 + k - t / 2., cy0 + k - t / 2.),
                (x + w * 0.95, y + h),
                t * 1.3,
                color,
            );
        },
    )
    .w(px(cell.w))
    .h(px(cell.h))
    .flex_shrink_0()
}

/// The bar in the tui skin: one row of cells (more where the caption needs
/// them, the content row centred), the marks as glyphs of the mono font or
/// small drawings, each on whole cells of the window's grid.
#[allow(clippy::too_many_arguments)]
fn render_tui(
    state: ToolbarState,
    theme: &Theme,
    m: &Metrics,
    cell: skin::Cell,
    window: &Window,
    empty: Option<AnyElement>,
    on_toggle: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    on_branch: impl Fn(&mut Window, &mut App) + Clone + 'static,
    on_smart: impl Fn(Point<Pixels>, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let rows = tui_rows(
        cell,
        state.traffic_lights,
        state.caption == Caption::Windows,
    );
    let height = cell.rows(rows);
    let row_top = px(((rows - 1) as f32 * cell.h / 2.).floor());
    let window_cols = skin::Cell::fit(window.viewport_size().width, cell.w);
    let mac = cfg!(target_os = "macos");
    let mark = theme.icon_primary;

    // Left: the main menu (not on macOS), the panel toggles, the tools.
    let lead = if state.traffic_lights {
        (crate::theme::metrics::TRAFFIC_LIGHTS_WIDTH / cell.w).ceil() as usize
    } else {
        1
    };
    let opens = [state.left_open, state.bottom_open, state.right_open];
    let labels = [
        "Toggle Left Panel",
        "Toggle Bottom Panel",
        "Toggle Right Panel",
    ];
    let toggles = (0..3).map(|ix| {
        let f = on_toggle.clone();
        let hint = state.toggle_hints[ix].clone();
        let label = labels[ix];
        tui_cell_button(("panel-toggle", ix), 2, cell, theme)
            .map(|b| match hint {
                Some(h) => b.tooltip(Tooltip::with_detail(label, h)),
                None => b.tooltip(Tooltip::text(label)),
            })
            .on_click(move |_, window, cx| f(ix, window, cx))
            .child(paint_toggle(ix, opens[ix], cell, mark))
    });
    let left = div()
        .absolute()
        .top_0()
        .left(cell.cols(lead))
        .h(px(cell.h))
        .flex()
        .gap(px(cell.w))
        .when(!mac, |d| {
            d.child(
                tui_cell_button("menu", 1, cell, theme)
                    .text_color(mark)
                    .tooltip(Tooltip::text("Main Menu"))
                    .on_click(|_, window, cx| {
                        if may_open(Button::MainMenu, cx) {
                            window.dispatch_action(Box::new(ShowMainMenu), cx)
                        }
                    })
                    .child("⋮"),
            )
        })
        .children(toggles)
        .child(
            tui_cell_button("tools", 1, cell, theme)
                .text_color(mark)
                .tooltip(Tooltip::text("Tools"))
                .on_click(|_, window, cx| {
                    if may_open(Button::Tools, cx) {
                        window.dispatch_action(Box::new(GotoTool), cx)
                    }
                })
                .child("∷"),
        );
    let left_end = lead + if mac { 0 } else { 2 } + 3 * 3 + 1;

    // Right: smart mode, run, search, notifications, settings; then the
    // caption buttons on Windows.
    let caption_cols = if state.caption.shown() { 3 * 3 } else { 0 };
    let unread = state.unread_notifications;
    let bell = if unread > 0 {
        format!("●{unread}")
    } else if state.notifications_muted {
        "⊘".to_string()
    } else {
        "○".to_string()
    };
    let bell_cols = skin::Cell::text_cols(&bell);
    let right_cols = 4 + bell_cols + 4;
    let right_start = window_cols
        .saturating_sub(caption_cols + 1 + right_cols)
        .max(left_end + 1);
    let smart = {
        let on_smart = on_smart.clone();
        let open = state.smart_card_open;
        let tint = match state.smart {
            SmartIndicator::Off => theme.icon_primary,
            SmartIndicator::Starting | SmartIndicator::On => theme.smart_mode_enabled,
            SmartIndicator::Error => theme.smart_mode_error,
        };
        let fill = match state.smart {
            SmartIndicator::Off => theme.ghost_pressed,
            _ => tint,
        };
        tui_cell_button("smart-mode", 1, cell, theme)
            .text_color(if open && state.smart != SmartIndicator::Off {
                theme.text_bright
            } else {
                tint
            })
            .when(open, |d| d.bg(fill))
            .tooltip(Tooltip::text("Smart Mode"))
            .on_click(move |event, window, cx| {
                if may_open(Button::SmartMode, cx) {
                    on_smart(event.position(), window, cx)
                }
            })
            .child("⚡")
    };
    let right = div()
        .absolute()
        .top_0()
        .left(cell.cols(right_start))
        .h(px(cell.h))
        .flex()
        .gap(px(cell.w))
        .child(smart)
        .child(
            tui_cell_button("run", 1, cell, theme)
                .text_color(mark)
                .tooltip(Tooltip::text("Run & Debug"))
                .on_click(|_, window, cx| {
                    if may_open(Button::Run, cx) {
                        window.dispatch_action(Box::new(RunAndDebug), cx)
                    }
                })
                // Fleet's outlined triangle, unchanged while debugging (batch 13).
                .child("▷"),
        )
        .child(
            tui_cell_button("search", 1, cell, theme)
                .tooltip(Tooltip::text("Search Everywhere"))
                .on_click(|_, window, cx| {
                    if may_open(Button::Search, cx) {
                        window.dispatch_action(Box::new(GotoEverything), cx)
                    }
                })
                .child(paint_search(cell, mark)),
        )
        .child(
            tui_cell_button("notifications", bell_cols, cell, theme)
                .text_color(if unread > 0 {
                    theme.smart_mode_enabled
                } else {
                    mark
                })
                .when(!state.notifications_open, |b| {
                    b.tooltip(Tooltip::text("Notifications"))
                })
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleNotifications), cx))
                .child(bell),
        )
        .child(
            tui_cell_button("settings", 1, cell, theme)
                .text_color(mark)
                .when(!state.settings_menu_open, |b| {
                    b.tooltip(Tooltip::text("Settings"))
                })
                .on_click(|_, window, cx| {
                    if may_open(Button::Settings, cx) {
                        window.dispatch_action(Box::new(ShowSettingsMenu), cx)
                    }
                })
                .relative()
                .child({
                    let bounds = state.settings_bounds.clone();
                    gpui::canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                        .absolute()
                        .size_full()
                })
                .child("≡"),
        );

    // Centre: the workspace and the branch tag, on whole cells.
    let max_name = ((m.title_name_max_width / cell.w) as usize).max(4);
    let name: String = {
        let n = state.workspace_name.to_string();
        if n.chars().count() > max_name {
            let mut s: String = n.chars().take(max_name - 1).collect();
            s.push('…');
            s
        } else {
            n
        }
    };
    let branch = state.branch.clone();
    let title_cols = 2
        + skin::Cell::text_cols(&name)
        + branch
            .as_ref()
            .map(|b| 2 + 2 + skin::Cell::text_cols(b))
            .unwrap_or(0);
    let title_start = (window_cols.saturating_sub(title_cols) / 2).max(left_end + 1);
    let title = div()
        .absolute()
        .top_0()
        .left(cell.cols(title_start))
        .h(px(cell.h))
        .flex()
        .whitespace_nowrap()
        .text_color(theme.text_primary)
        .child(div().w(cell.cols(2)).text_color(mark).child("⊡"))
        .child({
            let on_click = state.name_menu.on_click.clone();
            let bounds = state.name_menu.bounds.clone();
            div()
                .id("workspace-name")
                .relative()
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if may_open(Button::WorkspaceName, cx) {
                        on_click(window, cx)
                    }
                })
                .child(SharedString::from(name))
                .child(
                    gpui::canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                )
        })
        .children(branch.map(|branch| {
            let on_branch = on_branch.clone();
            let cols = 2 + skin::Cell::text_cols(&branch);
            div().flex().child(div().w(cell.cols(2))).child(
                tui_cell_button("branch-tag", cols, cell, theme)
                    .tooltip(Tooltip::text(format!("Current Branch: {branch}")))
                    .on_click(move |_, window, cx| {
                        if may_open(Button::Branch, cx) {
                            on_branch(window, cx)
                        }
                    })
                    .child(state.branch_anchor.marker(0.))
                    .child(paint_branch(cell, mark))
                    .child(div().w(px(cell.w)))
                    .child(branch),
            )
        }));

    let captions = state.caption.shown().then(|| {
        let maximized = state.maximized;
        let linux = state.caption == Caption::Linux;
        let button = |id: &'static str, glyph: &'static str, area: WindowControlArea| {
            let close = matches!(area, WindowControlArea::Close);
            div()
                .id(id)
                .w(cell.cols(3))
                .h(px(cell.h))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .occlude()
                .text_color(theme.icon_primary)
                .hover(move |s| {
                    if close {
                        s.bg(caption_close_hover()).text_color(gpui::white())
                    } else {
                        s.bg(theme.list_bg_hovered)
                    }
                })
                .window_control_area(area)
                .when(linux, |d| {
                    d.on_click(move |_, window, cx| caption_clicked(area, window, cx))
                })
                .child(glyph)
        };
        div()
            .absolute()
            .top_0()
            .left(cell.cols(window_cols.saturating_sub(caption_cols)))
            .h(px(cell.h))
            .flex()
            .child(button("caption-minimize", "–", WindowControlArea::Min))
            .child(button(
                "caption-maximize",
                if maximized { "◫" } else { "□" },
                WindowControlArea::Max,
            ))
            .child(button("caption-close", "×", WindowControlArea::Close))
    });

    div()
        .id("toolbar")
        .h(height)
        .w_full()
        .flex_shrink_0()
        .relative()
        .font_family(theme.mono_font.clone())
        .text_size(px(cell.font_size))
        .line_height(px(cell.h))
        .when(state.caption == Caption::Windows, |d| {
            d.window_control_area(WindowControlArea::Drag)
        })
        .children(empty)
        .child(
            div()
                .absolute()
                .left_0()
                .top(row_top)
                .w_full()
                .h(px(cell.h))
                .child(title)
                .child(left)
                .child(right)
                .children(captions),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;
    use MouseButton::{Left, Middle, Right};

    /// The logo's bitmap is as wide as the device pixels it shows on: gpui
    /// draws at twice the factor over the file's 16 and cuts down.
    #[test]
    fn the_logo_is_drawn_at_its_device_pixels() {
        assert_eq!(logo_pixels(16., 1.), 16);
        assert_eq!(logo_pixels(48., 2.), 96);
        assert_eq!(logo_pixels(16. * 1.1, 1.25), 22);
        for pixels in 1..400 {
            let drawn = 16. * (logo_factor(pixels) * gpui::SMOOTH_SVG_SCALE_FACTOR);
            assert_eq!(drawn as u32, pixels);
        }
    }

    /// A second click on a button closes its popup (the press does) and
    /// opens nothing; a click on another button opens that one's, and a
    /// click after the popup went some other way (Escape, a row) opens it.
    #[test]
    fn a_click_on_the_open_popups_button_does_not_reopen_it() {
        assert!(click_opens(None, Button::MainMenu));
        assert!(!click_opens(Some(Button::MainMenu), Button::MainMenu));
        assert!(click_opens(Some(Button::MainMenu), Button::Tools));
        assert!(click_opens(Some(Button::Tools), Button::Search));
        assert!(!click_opens(Some(Button::SmartMode), Button::SmartMode));
    }

    /// The groups' extents at zoom 1, counted by hand: Linux's and Windows'
    /// left group is the pad, seven 28 px buttons, the separator's 1 + 4 + 4
    /// and seven 4 px gaps; macOS's has neither logo nor menu and starts past
    /// the traffic lights. The right group is five buttons and four gaps, then
    /// the pad, or on Windows two gaps, the pad and three caption buttons.
    #[test]
    fn the_groups_reach_where_their_boxes_do() {
        let m = Metrics::at(1.);
        assert_eq!(left_group_end(&m, false, false), 4. + 196. + 9. + 28.);
        assert_eq!(left_group_end(&m, true, true), 78. + 140. + 9. + 20.);
        assert_eq!(left_group_end(&m, true, false), 4. + 140. + 9. + 20.);
        assert_eq!(right_group_width(&m, Caption::None), 140. + 16. + 4.);
        // Linux's round buttons: 10 from Settings, three of 20 with 8
        // between, 13 to the window's edge.
        let linux = right_group_width(&m, Caption::Linux);
        assert!((linux - (156. + 10. + 76. + 13.)).abs() < 1e-3);
        let caption = right_group_width(&m, Caption::Windows);
        assert!((caption - (160. + 8. + 2. + 3. * 46.67)).abs() < 1e-3);
        // Zoomed, everything but the traffic lights and the separator's
        // 1 px line scales.
        let z = Metrics::at(2.);
        assert_eq!(left_group_end(&z, false, false), 2. * 236. + 1.);
        assert_eq!(left_group_end(&z, true, true), 78. + 2. * 168. + 1.);
    }

    /// Fleet's order (2026-12-09 screencast): nothing moves while the
    /// groups are 38 apart; then Collaborate and the room shrink together,
    /// Collaborate down to its icon (12), then it goes; then Tools, which
    /// takes the separator with it; then the right panel's toggle.
    #[test]
    fn the_left_group_gives_way_from_its_end() {
        use LeftItem::{Button as B, Separator as S};
        let items = [
            (B, 28.),
            (B, 28.),
            (B, 28.),
            (B, 28.),
            (B, 28.),
            (S, 9.),
            (B, 28.),
            (B, 28.),
        ];
        let fit = |right_start: f32| left_fit(&items, 4., 4., right_start, 38., 12., 5);
        // Everything ends at 4 + 7 * 28 + 9 + 7 * 4 = 237.
        assert_eq!(fit(400.), (8, 0.));
        assert_eq!(fit(237. + 38.), (8, 0.));
        // 10 short: Collaborate pressed in by 5, the room 33.
        assert_eq!(fit(237. + 28.), (8, 5.));
        assert_eq!(fit(237. + 14.), (8, 12.));
        // Past its icon: Collaborate goes; Tools ends at 205, 46 from the right group.
        assert_eq!(fit(237. + 13.), (7, 0.));
        assert_eq!(fit(205. + 30.), (7, 4.));
        // Tools goes with the separator: the right toggle ends at 160.
        assert_eq!(fit(205. + 13.), (5, 0.));
        assert_eq!(fit(352. - 160.), (5, 0.));
        // The logo, the main menu and the toggles never go, nor press in.
        assert_eq!(fit(160. + 14.), (5, 0.));
        assert_eq!(fit(0.), (5, 0.));
        // With nothing to keep, everything may go.
        assert_eq!(left_fit(&items, 4., 4., 0., 38., 12., 0), (0, 0.));
    }

    /// Past the least width (zoomed after the window opened): the toggles go
    /// from the end down to the logo and the menu, then the right group from
    /// its start, Settings always staying.
    #[test]
    fn past_the_least_width_whole_buttons_give_way() {
        // Linux at zoom 1: 5 kept left buttons from 4, 5 right ones, the pad.
        let fit = |w: f32| squeeze(w, 4., 28., 4., (5, 2), 5, 4.);
        let whole = 4. + 156. + 4. + 156. + 4.;
        assert_eq!(fit(whole), (5, 0));
        assert_eq!(fit(1000.), (5, 0));
        // A pixel short: the right panel's toggle goes, then the others.
        assert_eq!(fit(whole - 1.), (4, 0));
        assert_eq!(fit(whole - 32.), (4, 0));
        assert_eq!(fit(whole - 33.), (3, 0));
        assert_eq!(fit(whole - 96.), (2, 0));
        // Then Smart Mode, Run, Search and the bell.
        assert_eq!(fit(whole - 97.), (2, 1));
        assert_eq!(fit(whole - 96. - 128.), (2, 4));
        // Settings, the logo and the menu always stay.
        assert_eq!(fit(0.), (2, 4));
        // macOS keeps no left button.
        assert_eq!(squeeze(0., 78., 28., 4., (3, 0), 5, 4.), (0, 4));
    }

    #[test]
    fn opening_at_the_minimum_width_keeps_both_groups_on_windows() {
        let keep = if cfg!(target_os = "macos") { 3 } else { 5 };
        for zoom in [0.8, 1., 1.2, 1.55, 2.] {
            let m = windows_toolbar(Metrics::at(zoom), 1.);
            let width = least_width(&m, Caption::Windows);
            let end = right_group_width(&m, Caption::Windows)
                - 5. * m.toolbar_button
                - 4. * m.toolbar_gap;
            let start = if keep == 3 {
                crate::theme::metrics::TRAFFIC_LIGHTS_WIDTH
            } else {
                m.toolbar_pad_x
            };
            assert_eq!(
                squeeze(
                    width,
                    start,
                    m.toolbar_button,
                    m.toolbar_gap,
                    (keep, keep - 3),
                    5,
                    end
                ),
                (keep, 0)
            );
        }
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    #[test]
    fn the_least_window_keeps_the_toggles_and_the_right_group() {
        assert_eq!(least_width(&Metrics::at(1.), Caption::None), 352.);
        assert_eq!(least_width(&Metrics::at(2.), Caption::None), 648.);
    }

    #[test]
    fn the_whole_left_group_ends_where_left_group_end_says() {
        let m = Metrics::at(1.);
        let sep = 1. + 2. * m.toolbar_separator_margin;
        let b = m.toolbar_button;
        let items = [
            (LeftItem::Button, b),
            (LeftItem::Button, b),
            (LeftItem::Button, b),
            (LeftItem::Button, b),
            (LeftItem::Button, b),
            (LeftItem::Separator, sep),
            (LeftItem::Button, b),
            (LeftItem::Button, b),
        ];
        let end = left_group_end(&m, false, false);
        // Exactly the least room after it: nothing gives way yet.
        let fit = left_fit(
            &items,
            m.toolbar_pad_x,
            m.toolbar_gap,
            end + m.toolbar_groups_gap,
            m.toolbar_groups_gap,
            12.,
            5,
        );
        assert_eq!(fit, (8, 0.));
        let fit = left_fit(
            &items,
            m.toolbar_pad_x,
            m.toolbar_gap,
            end + m.toolbar_groups_gap - 2.,
            m.toolbar_groups_gap,
            12.,
            5,
        );
        assert_eq!(fit, (8, 1.));
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn windows_toolbar_centres_the_icon_inside_the_button() {
        for (zoom, top) in [
            (0.8, 9.),
            (0.9, 10.),
            (1., 10.),
            (1.1, 12.),
            (1.2, 13.),
            (1.3, 14.),
            (1.5, 15.),
            (1.7, 18.),
        ] {
            let m = windows_toolbar(Metrics::at(zoom), 1.);
            let (button, margin, pad) = windows_button_layout(&m, 1.);
            let y = (m.toolbar_height.round() - button + margin) / 2.;
            let inset = (button - m.icon_size + pad) / 2.;
            assert_eq!(y + inset, top, "{zoom}");
            assert_eq!(y.fract(), 0.);
            assert_eq!(inset.fract(), 0.);
        }
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn windows_toolbar_lines_up_both_sides_of_the_separator() {
        for (zoom, menu, divider, tools, search) in [
            (0.8, 34., 136., 149., 1043.),
            (0.9, 38., 151., 165., 1034.),
            (1., 42., 168., 183., 1023.),
            (1.1, 47., 185., 202., 1013.),
            (1.2, 51., 200., 218., 1004.),
            (1.3, 56., 221., 241., 993.),
            (1.5, 64., 253., 276., 973.),
            (1.7, 71., 283., 309., 954.),
        ] {
            let m = windows_toolbar(Metrics::at(zoom), 1.);
            let pitch = m.toolbar_button + m.toolbar_gap;
            let inset = ((m.toolbar_button - m.icon_size) / 2.).ceil();
            let x = m.toolbar_pad_x + pitch + inset;
            assert_eq!(x, menu, "menu at {zoom}");
            let line = m.toolbar_pad_x + 5. * pitch + m.toolbar_separator_margin;
            assert_eq!(line.floor(), divider, "divider at {zoom}");
            let last = left_group_end(&m, false, false) - m.toolbar_button + inset;
            assert_eq!(last - pitch, tools, "tools at {zoom}");
            let right = right_group_width(&m, Caption::Windows).floor();
            assert_eq!(
                1264. - right + 2. * pitch + inset,
                search,
                "search at {zoom}"
            );
        }
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn windows_toolbar_keeps_the_same_pitch_across_display_scales() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for percent in 70..=300 {
                let zoom = percent as f32 / 100.;
                let base = Metrics::at(zoom);
                let m = windows_toolbar(base, scale);
                let pixels = |width: f32| (width * scale).round();
                let pitch = pixels(base.toolbar_button + base.toolbar_gap);
                assert_eq!(pixels(m.toolbar_button) + pixels(m.toolbar_gap), pitch);
                let logo = pixels(
                    base.toolbar_pad_x
                        + (base.toolbar_button - base.logo_size - base.logo_inset_right) / 2.,
                );
                let space = pixels(m.toolbar_button) - pixels(m.icon_size);
                let icon = pixels(m.toolbar_pad_x) + (space / 2.).ceil();
                let shift = (base.logo_inset_right * scale / 2.).ceil();
                assert_eq!(icon, logo + shift, "{percent}% at {scale}");
                let (left, right) = windows_separator_margins(&m, scale);
                let insets = pixels(left) + pixels(right) + pixels(m.toolbar_gap);
                assert_eq!(
                    insets,
                    2. * pixels(base.toolbar_separator_margin + base.toolbar_gap / 2.),
                    "divider at {percent}% and {scale}"
                );
                assert!(caption_lead(Caption::Windows, &m) >= 0.);
            }
        }
    }

    #[test]
    fn windows_caption_buttons_stay_fixed_as_the_title_moves() {
        for (zoom, centre) in [
            (0.8, 612.),
            (1., 625.),
            (1.1, 632.),
            (1.3, 644.),
            (1.5, 656.),
            (1.7, 670.),
        ] {
            let m = windows_toolbar(Metrics::at(zoom), 1.);
            assert_eq!(caption_width(Caption::Windows, &m), 141.);
            assert_eq!(m.caption_glyph, 10.);
            let (offset, _) = windows_title_area(1264., &m);
            assert!((632. + offset - centre).abs() <= 2.);
        }
        let m = windows_toolbar(Metrics::at(1.1), 1.5);
        assert_eq!(caption_width(Caption::Windows, &m), 140.);
    }

    #[test]
    fn windows_branch_truncates_before_the_workspace_and_keeps_its_icon() {
        let m = windows_toolbar(Metrics::at(1.1), 1.);
        let fit = |width| {
            windows_branch_title(windows_title_area(width, &m).1, (56., 25.), 100., 13., &m)
        };
        assert_eq!(
            fit(1264.),
            Some(TitleFit {
                name: 56.,
                branch: Some(100.)
            })
        );
        let short = fit(960.).unwrap();
        assert_eq!(short.name, 56.);
        assert!((56. ..68.).contains(&short.branch.unwrap()));
        for (window, button) in [(916., 55.), (960., 77.), (1000., 97.)] {
            let label = fit(window).unwrap().branch.unwrap();
            assert_eq!(label + 2. * m.workspace_name_pad, button);
        }
        assert!((24. ..31.).contains(&fit(850.).unwrap().name));
        assert_eq!(
            fit(830.),
            Some(TitleFit {
                name: 0.,
                branch: Some(13.)
            })
        );
        for width in 770..916 {
            if let Some(title) = fit(width as f32) {
                assert!(title.name == 0. || title.name >= 25.);
                assert!(title
                    .branch
                    .is_some_and(|label| label == 0. || label >= 13.));
            }
        }
        assert_eq!(
            fit(780.),
            Some(TitleFit {
                name: 0.,
                branch: Some(0.)
            })
        );
        assert_eq!(fit(700.), None);
        for (z, least_name, least_branch) in [(1.5, 76., 87.), (1.7, 59., 31.)] {
            let m = windows_toolbar(Metrics::at(z), 1.);
            let room = windows_title_area(1264., &m).1;
            let fit = windows_branch_title(room, (100., 35.), 160., 22., &m).unwrap();
            assert!(fit.name >= least_name && fit.branch.unwrap() >= least_branch);
        }
    }

    /// The room is symmetric about the window's centre: the nearer group
    /// sets it, less the clearance and the name button's pad on both sides.
    #[test]
    fn the_title_room_is_centred_on_the_window() {
        // 1000 wide, left group to 237, right group 160 in from the right:
        // the left is nearer the centre (263 against 340).
        assert_eq!(title_room(1000., 237., 160., 4., 6.), 2. * (263. - 10.));
        // The right group nearer the centre.
        assert_eq!(title_room(1000., 100., 400., 4., 6.), 2. * (100. - 10.));
        // Narrower than the groups: no room, never a negative one.
        assert_eq!(title_room(400., 237., 160., 4., 6.), 0.);
        assert_eq!(title_room(0., 237., 160., 4., 6.), 0.);
    }

    /// The title gives way in order: the name truncates, then the branch
    /// label, then the tag goes and the name takes the room again, then the
    /// title goes.
    #[test]
    fn the_title_gives_way_name_first() {
        let name = (120., 20.);
        let branch = Some((40., 18.));
        let rest = 40.;
        let fit = |room| fit_title(room, name, branch, rest);
        let both = |name, branch| Some(TitleFit { name, branch });
        // Everything fits, with room to spare.
        assert_eq!(fit(500.), both(120., Some(40.)));
        assert_eq!(fit(200.), both(120., Some(40.)));
        // The name truncates first.
        assert_eq!(fit(150.), both(70., Some(40.)));
        assert_eq!(fit(100.), both(20., Some(40.)));
        // Then the branch label, down to its least.
        assert_eq!(fit(90.), both(20., Some(30.)));
        assert_eq!(fit(78.), both(20., Some(18.)));
        // Then the tag goes and the name takes the room.
        assert_eq!(fit(77.), both(77., None));
        assert_eq!(fit(20.), both(20., None));
        // Then nothing.
        assert_eq!(fit(19.), None);
        assert_eq!(fit(0.), None);
        // Without a branch the name alone.
        assert_eq!(fit_title(500., name, None, rest), both(120., None));
        assert_eq!(fit_title(60., name, None, rest), both(60., None));
        assert_eq!(fit_title(10., name, None, rest), None);
        // A text shorter than its "least" (one character) keeps its width.
        assert_eq!(fit_title(8., (8., 20.), None, rest), both(8., None));
    }

    const START: (f32, f32) = (300., 20.);
    const FAR: (f32, f32) = (340., 25.);

    fn at((x, y): (f32, f32)) -> Point<Pixels> {
        point(px(x), px(y))
    }

    /// The window's press events as the bar's empty part sees them.
    impl EmptyPress {
        fn down(&mut self, button: MouseButton, on_empty: bool, click_count: usize) {
            self.pressed_anywhere();
            if on_empty {
                self.pressed_empty(button, at(START), click_count);
            }
        }

        fn drag(&mut self, to: (f32, f32)) -> bool {
            self.moved(at(to), Some(Left), false)
        }

        fn up(&mut self) -> bool {
            self.released(Left, at(START), true)
        }
    }

    #[test]
    fn toolbar_drag_moves_the_window_once() {
        let mut press = EmptyPress::default();
        press.down(Left, true, 1);
        assert!(press.drag(FAR));
        // The system may keep the release: no further drag starts a move.
        assert!(!press.drag((400., 25.)));
        // A drag is not the first half of a double click.
        press.down(Left, true, 2);
        assert!(!press.up());
    }

    #[test]
    fn toolbar_click_moves_nothing() {
        let mut press = EmptyPress::default();
        press.down(Left, true, 1);
        assert!(!press.drag((301., 21.)));
        assert!(!press.up());
        assert!(!press.drag(FAR));
    }

    #[test]
    fn toolbar_double_click_acts_on_its_release() {
        let mut press = EmptyPress::default();
        for (count, acts) in [(1, false), (2, true), (3, false)] {
            press.down(Left, true, count);
            // A shaking hand does not stop it, nor does the pointer's
            // movement between the clicks.
            assert!(!press.drag((302., 21.)));
            assert_eq!(press.up(), acts, "click {count}");
            assert!(!press.moved(at((301., 20.)), None, false));
        }
    }

    #[test]
    fn toolbar_second_press_dragged_moves_the_window() {
        let mut press = EmptyPress::default();
        press.down(Left, true, 1);
        assert!(!press.up());
        press.down(Left, true, 2);
        assert!(press.drag(FAR));
        assert!(!press.up());
    }

    #[test]
    fn toolbar_controls_neither_move_nor_double_click() {
        let mut press = EmptyPress::default();
        // On a control, then dragged over the empty part.
        press.down(Left, false, 1);
        assert!(!press.drag(FAR));
        assert!(!press.up());
        press.down(Left, false, 2);
        assert!(!press.up());
        // Half of a double click on a control, either half.
        press.down(Left, false, 1);
        assert!(!press.up());
        press.down(Left, true, 2);
        assert!(!press.up());
        press.down(Left, true, 1);
        assert!(!press.up());
        press.down(Left, false, 2);
        assert!(!press.up());
        // Released on a control.
        press.down(Left, true, 1);
        assert!(!press.up());
        press.down(Left, true, 2);
        assert!(!press.released(Left, at(START), false));
    }

    #[test]
    fn toolbar_ended_press_never_moves_later() {
        type End = fn(&mut EmptyPress);
        let ends: [(&str, End); 7] = [
            ("released on the bar", |p| {
                p.up();
            }),
            ("released elsewhere", |p| {
                p.released(Left, at((-50., 900.)), false);
            }),
            ("released as the right button (ctrl)", |p| {
                p.released(Right, at(START), true);
            }),
            ("focus lost", EmptyPress::interrupted),
            ("release never seen, pointer moved", |p| {
                assert!(!p.moved(at(FAR), None, false));
            }),
            ("a press elsewhere", |p| p.down(Left, false, 1)),
            ("a file dragged in", |p| {
                assert!(!p.moved(at(FAR), Some(Left), true));
            }),
        ];
        for (name, end) in ends {
            let mut press = EmptyPress::default();
            press.down(Left, true, 1);
            end(&mut press);
            assert!(!press.drag(FAR), "{name}");
            assert!(!press.up(), "{name}");
            // The bar still works afterwards.
            press.down(Left, true, 1);
            assert!(press.drag(FAR), "{name}");
        }
    }

    #[test]
    fn toolbar_interruption_forgets_the_first_click() {
        let mut press = EmptyPress::default();
        press.down(Left, true, 1);
        assert!(!press.up());
        press.interrupted();
        press.down(Left, true, 2);
        assert!(!press.up());
    }

    #[test]
    fn toolbar_presses_are_each_windows_own() {
        let (mut a, mut b) = (EmptyPress::default(), EmptyPress::default());
        a.down(Left, true, 1);
        assert!(!b.drag(FAR));
        assert!(!b.up());
        b.down(Left, false, 1);
        b.interrupted();
        assert!(a.drag(FAR));
        // A click in one and a second in the other are no double click.
        a.down(Left, true, 1);
        assert!(!a.up());
        b.down(Left, true, 2);
        assert!(!b.up());
    }

    #[test]
    fn toolbar_other_buttons_do_nothing() {
        for button in [Right, Middle] {
            let mut press = EmptyPress::default();
            for count in [1, 2] {
                press.down(button, true, count);
                // Also when the drag says the left button, as macOS's ctrl
                // drags do.
                assert!(!press.moved(at(FAR), Some(button), false));
                assert!(!press.drag(FAR));
                assert!(!press.released(button, at(START), true));
            }
            // Not half of a double click either.
            press.down(Left, true, 1);
            assert!(!press.up());
            press.down(button, true, 1);
            assert!(!press.released(button, at(START), true));
            press.down(Left, true, 2);
            assert!(!press.up());
        }
    }
}
