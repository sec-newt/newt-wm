use std::cell::RefCell;
use std::cmp::max;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::iter::zip;
use std::rc::Rc;

use niri_config::{Action, Bind, Config, Key, ModKey, Modifiers, Trigger};
use pangocairo::cairo::{self, ImageSurface};
use pangocairo::pango::{AttrColor, AttrInt, AttrList, AttrString, FontDescription, Weight};
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::input::keyboard::xkb::keysym_get_name;
use smithay::output::{Output, WeakOutput};
use smithay::reexports::gbm::Format as Fourcc;
use smithay::utils::{Scale, Transform};

use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};
use crate::utils::{output_size, to_physical_precise_round};

const PADDING: i32 = 8;
// const MARGIN: i32 = PADDING * 2;
const FONT: &str = "sans";
const BORDER: i32 = 4;
const LINE_INTERVAL: i32 = 2;
/// Space between columns, in multiples of PADDING.
const COLUMN_GAP: i32 = 4;
const MIN_TEXT_SIZE: f64 = 8.;
const TITLE: &str = "Important Hotkeys";

pub struct HotkeyOverlay {
    is_open: bool,
    config: Rc<RefCell<Config>>,
    mod_key: ModKey,
    /// The mode whose keys are shown, if the overlay was opened inside one.
    mode: Option<String>,
    buffers: RefCell<HashMap<WeakOutput, RenderedOverlay>>,
}

pub struct RenderedOverlay {
    buffer: Option<TextureBuffer<GlesTexture>>,
    /// Logical output size (width, height) the overlay was fitted to.
    fit_size: (i32, i32),
}

impl HotkeyOverlay {
    pub fn new(config: Rc<RefCell<Config>>, mod_key: ModKey) -> Self {
        Self {
            is_open: false,
            config,
            mod_key,
            mode: None,
            buffers: RefCell::new(HashMap::new()),
        }
    }

    /// Opens the overlay. Inside a mode it lists that mode's keys instead of the general ones.
    pub fn show(&mut self, mode: Option<&str>) -> bool {
        let mode = mode.map(str::to_owned);
        if self.mode != mode {
            self.mode = mode;
            self.buffers.borrow_mut().clear();
            if self.is_open {
                return true;
            }
        }
        if !self.is_open {
            self.is_open = true;
            true
        } else {
            false
        }
    }

    pub fn hide(&mut self) -> bool {
        if self.is_open {
            self.is_open = false;
            true
        } else {
            false
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// The mode whose keys are shown, if any.
    pub fn mode(&self) -> Option<&str> {
        self.mode.as_deref()
    }

    pub fn on_hotkey_config_updated(&mut self, mod_key: ModKey) {
        self.mod_key = mod_key;
        self.buffers.borrow_mut().clear();
    }

    pub fn render<R: NiriRenderer>(
        &self,
        renderer: &mut R,
        output: &Output,
    ) -> Option<PrimaryGpuTextureRenderElement> {
        if !self.is_open {
            return None;
        }

        let scale = output.current_scale().fractional_scale();
        let output_size = output_size(output);

        let mut buffers = self.buffers.borrow_mut();
        buffers.retain(|output, _| output.is_alive());

        // FIXME: should probably use the working area rather than view size.
        let weak = output.downgrade();
        let fit_size = (output_size.w.round() as i32, output_size.h.round() as i32);
        if let Some(rendered) = buffers.get(&weak) {
            if rendered.fit_size != fit_size {
                buffers.remove(&weak);
            } else if let Some(buffer) = &rendered.buffer {
                if buffer.texture_scale() != Scale::from(scale) {
                    buffers.remove(&weak);
                }
            }
        }

        let rendered = buffers.entry(weak).or_insert_with(|| {
            let renderer = renderer.as_gles_renderer();
            render(
                renderer,
                &self.config.borrow(),
                self.mod_key,
                self.mode.as_deref(),
                scale,
                fit_size,
            )
            .unwrap_or_else(|_| RenderedOverlay {
                buffer: None,
                fit_size,
            })
        });
        let buffer = rendered.buffer.as_ref()?;

        let size = buffer.logical_size();
        let location = (output_size.to_f64().to_point() - size.to_point()).downscale(2.);
        let mut location = location.to_physical_precise_round(scale).to_logical(scale);
        location.x = f64::max(0., location.x);
        location.y = f64::max(0., location.y);

        let elem = TextureRenderElement::from_texture_buffer(
            buffer.clone(),
            location,
            0.9,
            None,
            None,
            Kind::Unspecified,
        );

        Some(PrimaryGpuTextureRenderElement(elem))
    }

    pub fn a11y_text(&self) -> String {
        let config = self.config.borrow();
        let mode = self.mode.as_deref();

        let mut buf = String::new();
        writeln!(&mut buf, "{}", title(&config, mode)).unwrap();

        for (key, action) in rows(&config, mode) {
            let key = key.map(|key| key_name(true, self.mod_key, &key));
            let key = key.as_deref().unwrap_or("not bound");

            let action = match pango::parse_markup(&action, '\0') {
                Ok((_attrs, text, _accel)) => text,
                Err(_) => action.into(),
            };

            writeln!(&mut buf, "{key} {action}").unwrap();
        }

        buf
    }
}

/// The overlay's heading: the general one, or "Window mode keys" inside a mode.
fn title(config: &Config, mode: Option<&str>) -> String {
    match mode.filter(|name| config.find_mode(name).is_some()) {
        Some(name) => format!("{} mode keys", capitalize(name)),
        None => TITLE.to_owned(),
    }
}

/// The keys and descriptions to list. Inside a mode, every bind of that mode in config order,
/// except those with `hotkey-overlay-title=null`.
fn rows(config: &Config, mode: Option<&str>) -> Vec<(Option<Key>, String)> {
    if let Some(mode) = mode.and_then(|name| config.find_mode(name)) {
        return mode
            .binds
            .iter()
            .filter_map(|bind| match &bind.hotkey_overlay_title {
                Some(None) => None,
                Some(Some(title)) => Some((Some(bind.key), title.clone())),
                None => Some((Some(bind.key), action_name(&bind.action))),
            })
            .collect();
    }

    collect_actions(config)
        .into_iter()
        .filter_map(|action| format_bind(&config.binds.0, action))
        .collect()
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn format_bind(binds: &[Bind], action: &Action) -> Option<(Option<Key>, String)> {
    let mut bind_with_non_null = None;
    let mut bind_with_custom_title = None;
    let mut found_null_title = false;

    for bind in binds {
        if bind.action != *action {
            continue;
        }

        match &bind.hotkey_overlay_title {
            Some(Some(_)) => {
                bind_with_custom_title.get_or_insert(bind);
            }
            Some(None) => {
                found_null_title = true;
            }
            None => {
                bind_with_non_null.get_or_insert(bind);
            }
        }
    }

    if bind_with_custom_title.is_none() && found_null_title {
        return None;
    }

    let mut title = None;
    let key = if let Some(bind) = bind_with_custom_title.or(bind_with_non_null) {
        if let Some(Some(custom)) = &bind.hotkey_overlay_title {
            title = Some(custom.clone());
        }

        Some(bind.key)
    } else {
        None
    };
    let title = title.unwrap_or_else(|| action_name(action));

    Some((key, title))
}

/// The actions the general overlay lists, in order: the overlay key itself, then every bind
/// with a custom `hotkey-overlay-title` (your own picks, in config order), then niri's stock list.
fn collect_actions(config: &Config) -> Vec<&Action> {
    let binds = &config.binds.0;

    let mut actions = vec![&Action::ShowHotkeyOverlay];

    // Actions with a custom hotkey-overlay-title come first, so they are not buried under the
    // stock list.
    for bind in binds {
        if matches!(bind.hotkey_overlay_title, Some(Some(_))) && !actions.contains(&&bind.action) {
            actions.push(&bind.action);
        }
    }

    for action in stock_actions(config) {
        if !actions.contains(&action) {
            actions.push(action);
        }
    }

    if config.hotkey_overlay.hide_not_bound {
        // Only keep actions that have been bound, the overlay key itself included.
        actions.retain(|&action| binds.iter().any(|bind| bind.action == *action))
    }

    actions
}

/// niri's own list of important actions, shown after the custom-titled ones.
fn stock_actions(config: &Config) -> Vec<&Action> {
    let binds = &config.binds.0;

    let mut actions = Vec::new();

    // Prefer Quit(false) if found, otherwise try Quit(true), and if there's neither, fall back to
    // Quit(false).
    if binds.iter().any(|bind| bind.action == Action::Quit(false)) {
        actions.push(&Action::Quit(false));
    } else if binds.iter().any(|bind| bind.action == Action::Quit(true)) {
        actions.push(&Action::Quit(true));
    } else {
        actions.push(&Action::Quit(false));
    }

    actions.extend(&[
        &Action::CloseWindow,
        &Action::FocusColumnLeft,
        &Action::FocusColumnRight,
        &Action::MoveColumnLeft,
        &Action::MoveColumnRight,
        &Action::FocusWorkspaceDown,
        &Action::FocusWorkspaceUp,
    ]);

    // Prefer move-column-to-workspace-down, but fall back to move-window-to-workspace-down.
    if let Some(bind) = binds
        .iter()
        .find(|bind| matches!(bind.action, Action::MoveColumnToWorkspaceDown(_)))
    {
        actions.push(&bind.action);
    } else if binds
        .iter()
        .any(|bind| matches!(bind.action, Action::MoveWindowToWorkspaceDown(_)))
    {
        actions.push(&Action::MoveWindowToWorkspaceDown(true));
    } else {
        actions.push(&Action::MoveColumnToWorkspaceDown(true));
    }

    // Same for -up.
    if let Some(bind) = binds
        .iter()
        .find(|bind| matches!(bind.action, Action::MoveColumnToWorkspaceUp(_)))
    {
        actions.push(&bind.action);
    } else if binds
        .iter()
        .any(|bind| matches!(bind.action, Action::MoveWindowToWorkspaceUp(_)))
    {
        actions.push(&Action::MoveWindowToWorkspaceUp(true));
    } else {
        actions.push(&Action::MoveColumnToWorkspaceUp(true));
    }

    actions.extend(&[
        &Action::SwitchPresetColumnWidth,
        &Action::MaximizeColumn,
        &Action::ConsumeOrExpelWindowLeft,
        &Action::ConsumeOrExpelWindowRight,
        &Action::ToggleWindowFloating,
        &Action::SwitchFocusBetweenFloatingAndTiling,
        &Action::ToggleOverview,
        &Action::ZoomIn,
        &Action::ZoomOut,
    ]);

    // The rest of the display aids are shown when bound, so the default overlay stays the same.
    for action in [
        &Action::ZoomReset,
        &Action::ToggleInvert,
        &Action::ToggleScreenDim,
        &Action::ScreenDimOn,
        &Action::ScreenDimOff,
        &Action::ToggleCrt,
        &Action::CrtOff,
        &Action::ToggleDimInactive,
        &Action::ToggleFocusFlash,
    ] {
        if binds.iter().any(|bind| bind.action == *action) {
            actions.push(action);
        }
    }

    // Minimize is shown when bound.
    for action in [&Action::MinimizeWindow(None), &Action::RestoreMinimized] {
        if binds.iter().any(|bind| bind.action == *action) {
            actions.push(action);
        }
    }

    // Scratchpads are shown when bound, one line per bound name.
    for bind in binds {
        if matches!(
            bind.action,
            Action::ToggleScratchpad(_) | Action::MoveWindowToScratchpad(..)
        ) && !actions.contains(&&bind.action)
        {
            actions.push(&bind.action);
        }
    }

    // Screenshot is not as important, can omit if not bound.
    if let Some(bind) = binds
        .iter()
        .find(|bind| matches!(bind.action, Action::Screenshot(_, _)))
    {
        actions.push(&bind.action);
    }

    // Add the spawn actions.
    for bind in binds.iter().filter(|bind| {
        matches!(bind.action, Action::Spawn(_) | Action::SpawnSh(_))
            // Only show binds with Mod or Super to filter out stuff like volume up/down.
            && (bind.key.modifiers.contains(Modifiers::COMPOSITOR)
                || bind.key.modifiers.contains(Modifiers::SUPER))
            // Also filter out wheel and touchpad scroll binds.
            && matches!(bind.key.trigger, Trigger::Keysym(_))
    }) {
        let action = &bind.action;

        // We only show one bind for each action, so we need to deduplicate the Spawn actions.
        if !actions.contains(&action) {
            actions.push(action);
        }
    }

    actions
}

fn render(
    renderer: &mut GlesRenderer,
    config: &Config,
    mod_key: ModKey,
    mode: Option<&str>,
    scale: f64,
    output_size: (i32, i32),
) -> anyhow::Result<RenderedOverlay> {
    let _span = tracy_client::span!("hotkey_overlay::render");

    let padding: i32 = to_physical_precise_round(scale, PADDING);
    let line_interval: i32 = to_physical_precise_round(scale, LINE_INTERVAL);
    let column_gap = padding * COLUMN_GAP;

    let heading = title(config, mode);
    let mut rows = rows(config, mode);
    if rows.is_empty() {
        rows.push((None, String::from("This mode has no keys")));
    }
    let strings = rows
        .into_iter()
        .map(|(key, action)| {
            let key = key.map(|key| key_name(false, mod_key, &key));
            let key = key.as_deref().unwrap_or("(not bound)");
            let key = format!(" {key} ");
            (key, action)
        })
        .collect::<Vec<_>>();

    // The overlay (plus its border) should fit on the output. If a long list doesn't fit in one
    // column at the configured text size, split it into more columns; only if no number of
    // columns fits the width, shrink the text until it does (down to a floor of 8).
    let max_size = (
        to_physical_precise_round::<i32>(scale, output_size.0 - BORDER * 2),
        to_physical_precise_round::<i32>(scale, output_size.1 - BORDER * 2),
    );
    let mut text_size = f64::from(config.hotkey_overlay.text_size);
    let mut font = FontDescription::from_string(FONT);
    let (title_size, sizes, plan) = loop {
        font.set_absolute_size(to_physical_precise_round(
            scale,
            text_size * f64::from(pango::SCALE),
        ));
        let (title_size, sizes) = measure(&font, &heading, &strings)?;
        let plan = plan_columns(
            &sizes,
            title_size,
            padding,
            line_interval,
            column_gap,
            max_size,
        );
        match plan {
            Some(plan) => break (title_size, sizes, plan),
            None if text_size <= MIN_TEXT_SIZE => {
                // Nothing fits even at the smallest size: use one column and let it run off.
                let plan = plan_columns(
                    &sizes,
                    title_size,
                    padding,
                    line_interval,
                    column_gap,
                    (i32::MAX, i32::MAX),
                )
                .unwrap();
                break (title_size, sizes, plan);
            }
            None => text_size = (text_size * 0.9).min(text_size - 0.5).max(MIN_TEXT_SIZE),
        }
    };
    let (width, height) = (plan.width, plan.height);

    let bold = AttrList::new();
    bold.insert(AttrInt::new_weight(Weight::Bold));

    let attrs = AttrList::new();
    attrs.insert(AttrString::new_family("Monospace"));
    attrs.insert(AttrColor::new_background(12000, 12000, 12000));

    let surface = ImageSurface::create(cairo::Format::ARgb32, width, height)?;
    let cr = cairo::Context::new(&surface)?;
    cr.set_source_rgb(0.1, 0.1, 0.1);
    cr.paint()?;

    let layout = pangocairo::functions::create_layout(&cr);
    layout.context().set_round_glyph_positions(false);
    layout.set_font_description(Some(&font));

    cr.set_source_rgb(1., 1., 1.);

    cr.move_to(((width - title_size.0) / 2).into(), padding.into());
    layout.set_attributes(Some(&bold));
    layout.set_text(&heading);
    pangocairo::functions::show_layout(&cr, &layout);

    let top = padding + title_size.1 + padding;
    let mut x = padding;
    for (c, column) in plan.columns(strings.len()).enumerate() {
        let key_width = plan.key_widths[c];
        let mut y = top;
        for i in column {
            let (key, action) = &strings[i];
            let (key_size, action_size) = sizes[i];

            cr.move_to(x.into(), y.into());
            layout.set_attributes(Some(&attrs));
            layout.set_text(key);
            pangocairo::functions::show_layout(&cr, &layout);

            cr.move_to((x + key_width + padding).into(), y.into());
            let (attrs, text) = match pango::parse_markup(action, '\0') {
                Ok((attrs, text, _accel)) => (Some(attrs), text),
                Err(err) => {
                    warn!("error parsing markup for key {key}: {err}");
                    (None, action.into())
                }
            };
            layout.set_attributes(attrs.as_ref());
            layout.set_text(&text);
            pangocairo::functions::show_layout(&cr, &layout);

            y += max(key_size.1, action_size.1) + line_interval;
        }
        x += plan.column_width(c) + column_gap;
    }

    cr.move_to(0., 0.);
    cr.line_to(width.into(), 0.);
    cr.line_to(width.into(), height.into());
    cr.line_to(0., height.into());
    cr.line_to(0., 0.);
    cr.set_source_rgb(0.5, 0.8, 1.0);
    // Keep the border width even to avoid blurry edges.
    cr.set_line_width((f64::from(BORDER) / 2. * scale).round() * 2.);
    cr.stroke()?;
    drop(cr);

    let data = surface.take_data().unwrap();
    let buffer = TextureBuffer::from_memory(
        renderer,
        &data,
        Fourcc::Argb8888,
        (width, height),
        false,
        scale,
        Transform::Normal,
        Vec::new(),
    )?;

    Ok(RenderedOverlay {
        fit_size: output_size,
        buffer: Some(buffer),
    })
}

fn action_name(action: &Action) -> String {
    match action {
        Action::Quit(_) => String::from("Exit niri"),
        Action::ShowHotkeyOverlay => String::from("Show Important Hotkeys"),
        Action::CloseWindow => String::from("Close Focused Window"),
        Action::FocusColumnLeft => String::from("Focus Column to the Left"),
        Action::FocusColumnRight => String::from("Focus Column to the Right"),
        Action::MoveColumnLeft => String::from("Move Column Left"),
        Action::MoveColumnRight => String::from("Move Column Right"),
        Action::FocusWorkspaceDown => String::from("Switch Workspace Down"),
        Action::FocusWorkspaceUp => String::from("Switch Workspace Up"),
        Action::MoveColumnToWorkspaceDown(_) => String::from("Move Column to Workspace Down"),
        Action::MoveColumnToWorkspaceUp(_) => String::from("Move Column to Workspace Up"),
        Action::MoveWindowToWorkspaceDown(_) => String::from("Move Window to Workspace Down"),
        Action::MoveWindowToWorkspaceUp(_) => String::from("Move Window to Workspace Up"),
        Action::SwitchPresetColumnWidth => String::from("Switch Preset Column Widths"),
        Action::MaximizeColumn => String::from("Maximize Column"),
        Action::ConsumeOrExpelWindowLeft => String::from("Consume or Expel Window Left"),
        Action::ConsumeOrExpelWindowRight => String::from("Consume or Expel Window Right"),
        Action::ToggleWindowFloating => String::from("Move Window Between Floating and Tiling"),
        Action::SwitchFocusBetweenFloatingAndTiling => {
            String::from("Switch Focus Between Floating and Tiling")
        }
        Action::ToggleOverview => String::from("Open the Overview"),
        Action::ZoomIn => String::from("Zoom In"),
        Action::ZoomOut => String::from("Zoom Out"),
        Action::ZoomReset => String::from("Reset Zoom"),
        Action::ToggleInvert => String::from("Toggle Screen Invert"),
        Action::ToggleScreenDim => String::from("Toggle Screen Dim"),
        Action::ScreenDimOn => String::from("Turn Screen Dim On"),
        Action::ScreenDimOff => String::from("Turn Screen Dim Off"),
        Action::ToggleCrt => String::from("Cycle CRT Screen Effect"),
        Action::CrtOff => String::from("Turn Off CRT Screen Effect"),
        Action::SetCrtMode(mode) => format!("Set CRT Screen Effect: {mode:?}"),
        Action::ToggleDimInactive => String::from("Toggle Dimming Unfocused Windows"),
        Action::ToggleFocusFlash => String::from("Toggle Focus Flash"),
        Action::MinimizeWindow(_) => String::from("Minimize Focused Window"),
        Action::RestoreMinimized => String::from("Restore Last Minimized Window"),
        Action::RestoreWindow(_) => String::from("Restore Minimized Window"),
        Action::ToggleScratchpad(name) => format!("Toggle Scratchpad {}", escape_markup(name)),
        Action::MoveWindowToScratchpad(name, _) => {
            format!("Move Window to Scratchpad {}", escape_markup(name))
        }
        Action::FocusWindowUp => String::from("Focus Window Up"),
        Action::FocusWindowDown => String::from("Focus Window Down"),
        Action::MoveWindowUp => String::from("Move Window Up"),
        Action::MoveWindowDown => String::from("Move Window Down"),
        Action::FullscreenWindow => String::from("Toggle Fullscreen"),
        Action::CenterColumn => String::from("Center Column"),
        Action::SetColumnWidth(change) => format!("Change Column Width {}", size_change(change)),
        Action::SetWindowHeight(change) => format!("Change Window Height {}", size_change(change)),
        Action::MoveWindowToWorkspace(reference, _) => {
            format!("Move Window to Workspace {}", workspace_ref(reference))
        }
        Action::MoveColumnToWorkspace(reference, _) => {
            format!("Move Column to Workspace {}", workspace_ref(reference))
        }
        Action::FocusWorkspace(reference) => {
            format!("Switch to Workspace {}", workspace_ref(reference))
        }
        Action::EnterMode(name) => format!("{} Mode", escape_markup(&capitalize(name))),
        Action::ExitMode => String::from("Leave the Mode"),
        Action::SetZoom(level) => format!("Set Zoom to {}", level.0),
        Action::ZoomToWindow => String::from("Zoom to the Window"),
        Action::LocatePointer => String::from("Find the Pointer"),
        Action::TogglePointerTrail => String::from("Toggle Pointer Trail"),
        Action::Screenshot(_, _) => String::from("Take a Screenshot"),
        Action::Spawn(args) => format!(
            "Spawn <span face='monospace' bgcolor='#000000'>{}</span>",
            args.first().unwrap_or(&String::new())
        ),
        Action::SpawnSh(command) => format!(
            "Spawn <span face='monospace' bgcolor='#000000'>{}</span>",
            // Fairly crude but should get the job done in most cases.
            command.split_ascii_whitespace().next().unwrap_or("")
        ),
        // Anything else: its name with the words split, e.g. "Toggle Keyboard Shortcuts Inhibit".
        other => split_words(&format!("{other:?}")),
    }
}

/// `ToggleWindowRuleOpacity(..)` → "Toggle Window Rule Opacity".
fn split_words(debug: &str) -> String {
    let name = debug.split(['(', ' ', '{']).next().unwrap_or(debug);
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    escape_markup(&out)
}

fn size_change(change: &niri_ipc::SizeChange) -> String {
    use niri_ipc::SizeChange;
    match change {
        SizeChange::SetFixed(v) => format!("to {v}"),
        SizeChange::SetProportion(v) => format!("to {v}%"),
        SizeChange::AdjustFixed(v) => format!("by {v:+}"),
        SizeChange::AdjustProportion(v) => format!("by {v:+}%"),
    }
}

fn workspace_ref(reference: &niri_config::WorkspaceReference) -> String {
    use niri_config::WorkspaceReference;
    match reference {
        WorkspaceReference::Id(id) => format!("id {id}"),
        WorkspaceReference::Index(idx) => idx.to_string(),
        WorkspaceReference::Name(name) => escape_markup(name),
    }
}

fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn key_name(screen_reader: bool, mod_key: ModKey, key: &Key) -> String {
    let mut name = String::new();

    let has_comp_mod = key.modifiers.contains(Modifiers::COMPOSITOR);

    // Compositor mod goes first.
    if has_comp_mod {
        match mod_key {
            ModKey::Super => {
                name.push_str("Super + ");
            }
            ModKey::Alt => {
                name.push_str("Alt + ");
            }
            ModKey::Shift => {
                name.push_str("Shift + ");
            }
            ModKey::Ctrl => {
                name.push_str("Ctrl + ");
            }
            ModKey::IsoLevel3Shift => {
                name.push_str("Mod5 + ");
            }
            ModKey::IsoLevel5Shift => {
                name.push_str("Mod3 + ");
            }
        }
    }

    if key.modifiers.contains(Modifiers::SUPER) && !(has_comp_mod && mod_key == ModKey::Super) {
        name.push_str("Super + ");
    }
    if key.modifiers.contains(Modifiers::CTRL) && !(has_comp_mod && mod_key == ModKey::Ctrl) {
        name.push_str("Ctrl + ");
    }
    if key.modifiers.contains(Modifiers::SHIFT) && !(has_comp_mod && mod_key == ModKey::Shift) {
        name.push_str("Shift + ");
    }
    if key.modifiers.contains(Modifiers::ALT) && !(has_comp_mod && mod_key == ModKey::Alt) {
        name.push_str("Alt + ");
    }
    if key.modifiers.contains(Modifiers::ISO_LEVEL3_SHIFT)
        && !(has_comp_mod && mod_key == ModKey::IsoLevel3Shift)
    {
        name.push_str("Mod5 + ");
    }
    if key.modifiers.contains(Modifiers::ISO_LEVEL5_SHIFT)
        && !(has_comp_mod && mod_key == ModKey::IsoLevel5Shift)
    {
        name.push_str("Mod3 + ");
    }

    let pretty = match key.trigger {
        Trigger::Keysym(keysym) => prettify_keysym_name(screen_reader, &keysym_get_name(keysym)),
        Trigger::MouseLeft => String::from("Mouse Left"),
        Trigger::MouseRight => String::from("Mouse Right"),
        Trigger::MouseMiddle => String::from("Mouse Middle"),
        Trigger::MouseBack => String::from("Mouse Back"),
        Trigger::MouseForward => String::from("Mouse Forward"),
        Trigger::WheelScrollDown => String::from("Wheel Scroll Down"),
        Trigger::WheelScrollUp => String::from("Wheel Scroll Up"),
        Trigger::WheelScrollLeft => String::from("Wheel Scroll Left"),
        Trigger::WheelScrollRight => String::from("Wheel Scroll Right"),
        Trigger::TouchpadScrollDown => String::from("Touchpad Scroll Down"),
        Trigger::TouchpadScrollUp => String::from("Touchpad Scroll Up"),
        Trigger::TouchpadScrollLeft => String::from("Touchpad Scroll Left"),
        Trigger::TouchpadScrollRight => String::from("Touchpad Scroll Right"),
    };
    name.push_str(&pretty);

    name
}

fn prettify_keysym_name(screen_reader: bool, name: &str) -> String {
    let name = if screen_reader {
        name
    } else {
        match name {
            "slash" => "/",
            "comma" => ",",
            "period" => ".",
            "minus" => "-",
            "equal" => "=",
            "grave" => "`",
            "bracketleft" => "[",
            "bracketright" => "]",
            "adiaeresis" => "Ä",
            "ediaeresis" => "Ë",
            "idiaeresis" => "Ï",
            "odiaeresis" => "Ö",
            "udiaeresis" => "Ü",
            "ydiaeresis" => "Ÿ",
            "wdiaeresis" => "Ẅ",
            _ => name,
        }
    };

    let name = match name {
        "Next" => "Page Down",
        "Prior" => "Page Up",
        "Print" => "PrtSc",
        "Return" => "Enter",
        "space" => "Space",
        _ => name,
    };

    if name.len() == 1 && name.is_ascii() {
        name.to_ascii_uppercase()
    } else {
        name.into()
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;

    use super::*;

    #[track_caller]
    fn check(config: &str, action: Action) -> String {
        let config = Config::parse_mem(config).unwrap();
        if let Some((key, title)) = format_bind(&config.binds.0, &action) {
            let key = key.map(|key| key_name(false, ModKey::Super, &key));
            let key = key.as_deref().unwrap_or("(not bound)");
            format!(" {key} : {title}")
        } else {
            String::from("None")
        }
    }

    fn mode_rows(config: &str, mode: &str) -> (String, Vec<String>) {
        let config = Config::parse_mem(config).unwrap();
        let rows = rows(&config, Some(mode))
            .into_iter()
            .map(|(key, action)| {
                let key = key.map(|key| key_name(false, ModKey::Super, &key));
                format!("{} : {action}", key.unwrap_or_default())
            })
            .collect();
        (title(&config, Some(mode)), rows)
    }

    #[test]
    fn mode_overlay_lists_the_modes_keys() {
        let (title, rows) = mode_rows(
            r#"
            mode "window" {
                sticky
                binds {
                    Left { focus-column-left; }
                    Shift+Up { move-window-up; }
                    Ctrl+Right { set-column-width "+80"; }
                    "1" exit-mode=true { move-window-to-workspace 1; }
                    F hotkey-overlay-title="Fill the Screen" { fullscreen-window; }
                    Q hotkey-overlay-title=null { close-window; }
                    Escape { exit-mode; }
                }
            }
            "#,
            "window",
        );
        assert_eq!(title, "Window mode keys");
        assert_eq!(
            rows,
            [
                "Left : Focus Column to the Left",
                "Shift + Up : Move Window Up",
                "Ctrl + Right : Change Column Width by +80",
                "1 : Move Window to Workspace 1",
                "F : Fill the Screen",
                "Escape : Leave the Mode",
            ]
        );
    }

    #[test]
    fn unknown_mode_falls_back_to_the_general_list() {
        let config = Config::parse_mem("").unwrap();
        assert_eq!(title(&config, Some("nope")), TITLE);
        assert_eq!(rows(&config, Some("nope")), rows(&config, None));
    }

    #[test]
    fn action_names_are_never_fixme() {
        assert_eq!(
            action_name(&Action::ToggleKeyboardShortcutsInhibit),
            "Toggle Keyboard Shortcuts Inhibit"
        );
        assert_eq!(
            action_name(&Action::EnterMode(String::from("a11y"))),
            "A11y Mode"
        );
    }

    #[test]
    fn bound_display_aids_are_listed() {
        let config = Config::parse_mem(
            r#"
            binds {
                Mod+Alt+I { toggle-invert; }
                Mod+Alt+D { toggle-dim-inactive; }
            }
            "#,
        )
        .unwrap();
        let actions = collect_actions(&config);
        assert!(actions.contains(&&Action::ToggleInvert));
        assert!(actions.contains(&&Action::ToggleDimInactive));
        assert!(!actions.contains(&&Action::ToggleFocusFlash));
        assert_snapshot!(check(
            "binds {\n    Mod+Alt+I { toggle-invert; }\n}",
            Action::ToggleInvert
        ), @" Super + Alt + I : Toggle Screen Invert");
    }

    #[test]
    fn bound_minimize_actions_are_listed() {
        let config = Config::default();
        let actions = collect_actions(&config);
        assert!(!actions.contains(&&Action::MinimizeWindow(None)));
        assert!(!actions.contains(&&Action::RestoreMinimized));

        let binds = "binds {\n    Mod+Page_Down { minimize-window; }\n    Mod+Page_Up { restore-minimized; }\n}";
        let config = Config::parse_mem(binds).unwrap();
        let actions = collect_actions(&config);
        assert!(actions.contains(&&Action::MinimizeWindow(None)));
        assert!(actions.contains(&&Action::RestoreMinimized));
        assert_snapshot!(
            check(binds, Action::MinimizeWindow(None)),
            @" Super + Page Down : Minimize Focused Window"
        );
        assert_snapshot!(
            check(binds, Action::RestoreMinimized),
            @" Super + Page Up : Restore Last Minimized Window"
        );
    }

    #[test]
    fn bound_scratchpad_actions_are_listed() {
        let config = Config::default();
        let actions = collect_actions(&config);
        assert!(!actions
            .iter()
            .any(|a| matches!(a, Action::ToggleScratchpad(_))));

        let binds = "binds {\n    Mod+S { toggle-scratchpad \"magic\"; }\n    Mod+Shift+S { move-window-to-scratchpad \"magic\"; }\n}";
        let config = Config::parse_mem(binds).unwrap();
        let actions = collect_actions(&config);
        let toggle = Action::ToggleScratchpad(String::from("magic"));
        let to_pad = Action::MoveWindowToScratchpad(String::from("magic"), None);
        assert!(actions.contains(&&toggle));
        assert!(actions.contains(&&to_pad));
        assert_snapshot!(
            check(binds, toggle),
            @" Super + S : Toggle Scratchpad magic"
        );
        assert_snapshot!(
            check(binds, to_pad),
            @" Super + Shift + S : Move Window to Scratchpad magic"
        );
    }

    #[test]
    fn unbound_display_aids_are_not_listed() {
        let config = Config::default();
        let actions = collect_actions(&config);
        assert!(!actions.contains(&&Action::ToggleInvert));
        assert!(!actions.contains(&&Action::ZoomReset));
    }

    #[test]
    fn custom_titled_binds_come_first() {
        let config = Config::parse_mem(
            r#"
            binds {
                Mod+Shift+Slash { show-hotkey-overlay; }
                Mod+Q { close-window; }
                Mod+X hotkey-overlay-title="Close window" { close-window; }
                Mod+T hotkey-overlay-title="Terminal" { spawn "term"; }
                Mod+Left { focus-column-left; }
            }
            "#,
        )
        .unwrap();
        let titles = rows(&config, None)
            .into_iter()
            .map(|(_, title)| title)
            .collect::<Vec<_>>();
        assert_eq!(
            &titles[..4],
            [
                "Show Important Hotkeys",
                "Close window",
                "Terminal",
                "Exit niri",
            ]
        );
        // Close is listed once, under its custom title, not again in the stock list.
        assert_eq!(titles.iter().filter(|t| t.contains("Close")).count(), 1);
        assert!(titles.contains(&String::from("Focus Column to the Left")));
    }

    fn rows_of(n: usize) -> Vec<(Size, Size)> {
        vec![((100, 20), (300, 20)); n]
    }

    #[test]
    fn short_list_uses_one_column() {
        let plan = plan_columns(&rows_of(5), (200, 30), 8, 2, 32, (1000, 1000)).unwrap();
        assert_eq!(plan.rows_per_column, 5);
        assert_eq!(plan.key_widths.len(), 1);
        assert_eq!(plan.width, 100 + 8 + 300 + 16);
        // Title, padding, 5 rows with 4 gaps, padding top and bottom.
        assert_eq!(plan.height, 30 + 8 + 5 * 20 + 4 * 2 + 16);
    }

    #[test]
    fn tall_list_splits_into_columns() {
        // 40 rows need 40 * 22 = 880 px in one column; only ~500 fit.
        let plan = plan_columns(&rows_of(40), (200, 30), 8, 2, 32, (2000, 500)).unwrap();
        assert_eq!(plan.rows_per_column, 20);
        assert_eq!(plan.key_widths.len(), 2);
        assert!(plan.height <= 500);
        assert_eq!(plan.width, 2 * (100 + 8 + 300) + 32 + 16);
        let columns = plan.columns(40).collect::<Vec<_>>();
        assert_eq!(columns, [0..20, 20..40]);
    }

    #[test]
    fn uneven_columns_keep_list_order() {
        let plan = plan_columns(&rows_of(7), (10, 10), 0, 0, 0, (10_000, 70)).unwrap();
        let columns = plan.columns(7).collect::<Vec<_>>();
        assert_eq!(columns, [0..3, 3..6, 6..7]);
    }

    #[test]
    fn a_narrower_plan_with_more_columns_is_found() {
        // Rows 21 to 40 have long descriptions. Two columns put a long one in each and come out
        // too wide; three keep them together in the middle column and fit.
        let mut sizes = vec![((50, 20), (50, 20)); 60];
        for row in &mut sizes[20..40] {
            row.1 = (500, 20);
        }
        let plan = plan_columns(&sizes, (200, 30), 8, 2, 32, (1000, 1072)).unwrap();
        assert_eq!(plan.key_widths.len(), 3);
        assert!(plan.width <= 1000);
    }

    #[test]
    fn hide_not_bound_hides_an_unbound_overlay_key() {
        let config = Config::parse_mem(
            r#"
            hotkey-overlay {
                hide-not-bound
            }
            binds {
                Mod+Q { close-window; }
            }
            "#,
        )
        .unwrap();
        let actions = collect_actions(&config);
        assert!(!actions.contains(&&Action::ShowHotkeyOverlay));
        assert!(actions.contains(&&Action::CloseWindow));
    }

    #[test]
    fn too_wide_for_columns_needs_smaller_text() {
        // Two columns would fit the height but not the width.
        assert_eq!(
            plan_columns(&rows_of(40), (200, 30), 8, 2, 32, (600, 500)),
            None
        );
    }

    #[test]
    fn test_format_bind() {
        // Not bound.
        assert_snapshot!(check("", Action::Screenshot(true, None)), @" (not bound) : Take a Screenshot");

        // Bound with a default title.
        assert_snapshot!(
            check(
                r#"binds {
                    Mod+P { screenshot; }
                }"#,
                Action::Screenshot(true, None),
            ),
            @" Super + P : Take a Screenshot"
        );

        // Custom title.
        assert_snapshot!(
            check(
                r#"binds {
                    Mod+P hotkey-overlay-title="Hello" { screenshot; }
                }"#,
                Action::Screenshot(true, None),
            ),
            @" Super + P : Hello"
        );

        // Prefer first bind.
        assert_snapshot!(
            check(
                r#"binds {
                    Mod+P { screenshot; }
                    Print { screenshot; }
                }"#,
                Action::Screenshot(true, None),
            ),
            @" Super + P : Take a Screenshot"
        );

        // Prefer bind with custom title.
        assert_snapshot!(
            check(
                r#"binds {
                    Mod+P { screenshot; }
                    Print hotkey-overlay-title="My Cool Bind" { screenshot; }
                }"#,
                Action::Screenshot(true, None),
            ),
            @" PrtSc : My Cool Bind"
        );

        // Prefer first bind with custom title.
        assert_snapshot!(
            check(
                r#"binds {
                    Mod+P hotkey-overlay-title="First" { screenshot; }
                    Print hotkey-overlay-title="My Cool Bind" { screenshot; }
                }"#,
                Action::Screenshot(true, None),
            ),
            @" Super + P : First"
        );

        // Any bind with null title hides it.
        assert_snapshot!(
            check(
                r#"binds {
                    Mod+P { screenshot; }
                    Print hotkey-overlay-title=null { screenshot; }
                }"#,
                Action::Screenshot(true, None),
            ),
            @"None"
        );

        // Custom title takes preference over null.
        assert_snapshot!(
            check(
                r#"binds {
                    Mod+P hotkey-overlay-title="Hello" { screenshot; }
                    Print hotkey-overlay-title=null { screenshot; }
                }"#,
                Action::Screenshot(true, None),
            ),
            @" Super + P : Hello"
        );
    }
}

type Size = (i32, i32);

/// Pixel sizes of the heading and of each row's key and description at the given font.
fn measure(
    font: &FontDescription,
    heading: &str,
    strings: &[(String, String)],
) -> anyhow::Result<(Size, Vec<(Size, Size)>)> {
    let surface = ImageSurface::create(cairo::Format::ARgb32, 0, 0)?;
    let cr = cairo::Context::new(&surface)?;
    let layout = pangocairo::functions::create_layout(&cr);
    layout.context().set_round_glyph_positions(false);
    layout.set_font_description(Some(font));

    let bold = AttrList::new();
    bold.insert(AttrInt::new_weight(Weight::Bold));
    layout.set_attributes(Some(&bold));
    layout.set_text(heading);
    let title = layout.pixel_size();

    let mono = AttrList::new();
    mono.insert(AttrString::new_family("Monospace"));
    let sizes = strings
        .iter()
        .map(|(key, action)| {
            layout.set_attributes(Some(&mono));
            layout.set_text(key);
            let key = layout.pixel_size();
            layout.set_attributes(None);
            layout.set_markup(action);
            (key, layout.pixel_size())
        })
        .collect();
    Ok((title, sizes))
}

/// How the rows are split into columns, and the overlay's size in physical pixels.
#[derive(Debug, PartialEq)]
struct ColumnPlan {
    rows_per_column: usize,
    /// Width of the key part of each column.
    key_widths: Vec<i32>,
    /// Width of the description part of each column.
    action_widths: Vec<i32>,
    padding: i32,
    width: i32,
    height: i32,
}

impl ColumnPlan {
    /// The row indices in each column. Rows run down the first column, then the next, so the
    /// reading order is the list order.
    fn columns(&self, rows: usize) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
        let per = self.rows_per_column;
        (0..rows)
            .step_by(per)
            .map(move |start| start..(start + per).min(rows))
    }

    /// Width of column `c`: its keys, a gap, and its descriptions.
    fn column_width(&self, c: usize) -> i32 {
        self.key_widths[c] + self.padding + self.action_widths[c]
    }
}

/// Picks the fewest columns that make the overlay fit in `limit` (width, height). Returns `None`
/// if no number of columns fits, which means the text has to get smaller.
fn plan_columns(
    sizes: &[(Size, Size)],
    title: Size,
    padding: i32,
    line_interval: i32,
    column_gap: i32,
    limit: Size,
) -> Option<ColumnPlan> {
    let count = sizes.len().max(1);
    let mut last_per = 0;
    for columns in 1..=count {
        let per = count.div_ceil(columns);
        if per == last_per {
            continue;
        }
        last_per = per;

        let mut key_widths = Vec::new();
        let mut action_widths = Vec::new();
        let mut body_height = 0;
        for chunk in sizes.chunks(per) {
            key_widths.push(chunk.iter().map(|(k, _)| k.0).max().unwrap_or(0));
            action_widths.push(chunk.iter().map(|(_, a)| a.0).max().unwrap_or(0));
            let h = chunk.iter().map(|(k, a)| max(k.1, a.1)).sum::<i32>()
                + (chunk.len() as i32 - 1) * line_interval;
            body_height = max(body_height, h);
        }

        let body_width = zip(&key_widths, &action_widths)
            .map(|(k, a)| k + padding + a)
            .sum::<i32>()
            + (key_widths.len() as i32 - 1).max(0) * column_gap;
        let width = max(body_width, title.0) + padding * 2;
        let height = title.1 + padding + body_height + padding * 2;

        // Too wide is not the end: more columns can group the long descriptions together and
        // come out narrower.
        if height <= limit.1 && width <= limit.0 {
            return Some(ColumnPlan {
                rows_per_column: per,
                key_widths,
                action_widths,
                padding,
                width,
                height,
            });
        }
    }
    None
}
