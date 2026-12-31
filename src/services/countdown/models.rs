use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// Warning state for countdown cards based on time remaining
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CountdownWarningState {
    /// More than 1 day remaining
    #[default]
    Normal,
    /// 1 day or less, but more than 1 hour
    Approaching,
    /// 1 hour or less, but more than 5 minutes
    Imminent,
    /// 5 minutes or less, but event hasn't started
    Critical,
    /// Event has started (time <= 0)
    Starting,
}

/// Configuration for countdown card notifications
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CountdownNotificationConfig {
    pub enabled: bool,
    pub use_visual_warnings: bool,
    pub use_system_notifications: bool,
    pub warning_thresholds: WarningThresholds,
}

impl Default for CountdownNotificationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            use_visual_warnings: true,
            use_system_notifications: true,
            warning_thresholds: WarningThresholds::default(),
        }
    }
}

/// Thresholds for different warning states
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WarningThresholds {
    /// Hours before event to enter "approaching" state (default: 24)
    pub approaching_hours: u32,
    /// Hours before event to enter "imminent" state (default: 1)
    pub imminent_hours: u32,
    /// Minutes before event to enter "critical" state (default: 5)
    pub critical_minutes: u32,
}

impl Default for WarningThresholds {
    fn default() -> Self {
        Self {
            approaching_hours: 24,
            imminent_hours: 1,
            critical_minutes: 5,
        }
    }
}

/// Configuration for auto-dismiss behavior
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CountdownAutoDismissConfig {
    pub enabled: bool,
    pub on_event_start: bool,
    pub on_event_end: bool,
    pub delay_seconds: u32,
}

impl Default for CountdownAutoDismissConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            on_event_start: true,
            on_event_end: false,
            delay_seconds: 10,
        }
    }
}

/// Unique identifier for countdown cards. We start with a monotonic u64 so we
/// can serialize it easily and evolve to UUIDs later if needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CountdownCardId(pub u64);

/// Geometry data we persist for each card so they reopen at the same spot.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
pub struct CountdownCardGeometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl CountdownCardGeometry {
    /// Check if this geometry is plausible (has reasonable size and position)
    pub fn is_plausible(&self) -> bool {
        // Valid desktops can span more than 10,000 points. The display
        // backend checks visibility against the connected outputs.
        self.width >= 20.0
            && self.height >= 20.0
            && self.width.is_finite()
            && self.height.is_finite()
            && self.x.is_finite()
            && self.y.is_finite()
    }

    /// Sanitize this geometry to ensure it's visible on at least one monitor.
    /// The `monitors` parameter is a list of (x, y, width, height) tuples for
    /// each connected monitor.  If the geometry doesn't overlap any monitor by
    /// at least 200×100 px, it is repositioned to `default_pos`.
    pub fn sanitize_for_monitors(
        &self,
        monitors: &[(f32, f32, f32, f32)],
        default_pos: (f32, f32),
    ) -> Self {
        if monitors.is_empty() {
            return *self;
        }
        // Basic validity check first (NaN, infinite, tiny)
        if !self.is_plausible() {
            log::warn!(
                "Geometry {:?} is not plausible, resetting to default position {:?}",
                self,
                default_pos
            );
            return Self {
                x: default_pos.0,
                y: default_pos.1,
                width: self.width.clamp(100.0, 800.0),
                height: self.height.clamp(100.0, 600.0),
            };
        }

        // Check whether the window overlaps any monitor significantly
        let min_overlap_x: f32 = 200.0;
        let min_overlap_y: f32 = 100.0;

        let visible = monitors.iter().any(|&(mx, my, mw, mh)| {
            let overlap_left = mx.max(self.x);
            let overlap_right = (mx + mw).min(self.x + self.width);
            let overlap_top = my.max(self.y);
            let overlap_bottom = (my + mh).min(self.y + self.height);

            let h = overlap_right - overlap_left;
            let v = overlap_bottom - overlap_top;

            // For small windows, require proportional overlap instead
            h >= min_overlap_x.min(self.width * 0.5) && v >= min_overlap_y.min(self.height * 0.5)
        });

        if visible {
            return *self;
        }

        // Not visible — move to default_pos (clamped to the first monitor)
        log::warn!(
            "Geometry {:?} is not visible on any of {} monitor(s), \
             resetting to default position {:?}",
            self,
            monitors.len(),
            default_pos
        );
        Self {
            x: default_pos.0,
            y: default_pos.1,
            width: self.width,
            height: self.height,
        }
    }
}

/// Visual preferences that persist per card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CountdownCardVisuals {
    pub accent_color: Option<String>,
    pub always_on_top: bool,
    #[serde(default = "default_use_default_title_bg")]
    pub use_default_title_bg: bool,
    #[serde(default = "default_title_bg_color")]
    pub title_bg_color: RgbaColor,
    #[serde(default = "default_use_default_title_fg")]
    pub use_default_title_fg: bool,
    #[serde(default = "default_title_fg_color")]
    pub title_fg_color: RgbaColor,
    #[serde(default = "default_title_font_size")]
    pub title_font_size: f32,
    #[serde(default = "default_use_default_body_bg")]
    pub use_default_body_bg: bool,
    #[serde(default = "default_body_bg_color")]
    pub body_bg_color: RgbaColor,
    #[serde(default = "default_use_default_days_fg")]
    pub use_default_days_fg: bool,
    #[serde(default = "default_days_fg_color")]
    pub days_fg_color: RgbaColor,
    #[serde(default = "default_days_font_size")]
    pub days_font_size: f32,
}

impl Default for CountdownCardVisuals {
    fn default() -> Self {
        Self {
            accent_color: None,
            always_on_top: false,
            use_default_title_bg: false,
            title_bg_color: default_title_bg_color(),
            use_default_title_fg: false,
            title_fg_color: default_title_fg_color(),
            title_font_size: default_title_font_size(),
            use_default_body_bg: false,
            body_bg_color: default_body_bg_color(),
            use_default_days_fg: false,
            days_fg_color: default_days_fg_color(),
            days_font_size: default_days_font_size(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_hex_str(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
        if hex.len() != 6 && hex.len() != 8 {
            return None;
        }

        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        let a = if hex.len() == 8 {
            u8::from_str_radix(&hex[6..8], 16).ok()?
        } else {
            255
        };

        Some(RgbaColor::new(r, g, b, a))
    }
}

impl Default for RgbaColor {
    fn default() -> Self {
        RgbaColor::new(0, 0, 0, 255)
    }
}

pub(crate) const fn default_title_bg_color() -> RgbaColor {
    RgbaColor::new(10, 34, 145, 255)
}

pub(crate) const fn default_title_fg_color() -> RgbaColor {
    RgbaColor::new(255, 255, 255, 255)
}

pub(crate) const fn default_title_font_size() -> f32 {
    20.0
}

pub(crate) const fn default_body_bg_color() -> RgbaColor {
    RgbaColor::new(103, 176, 255, 255)
}

pub(crate) const fn default_days_fg_color() -> RgbaColor {
    RgbaColor::new(15, 32, 70, 255)
}

pub(crate) const fn default_days_font_size() -> f32 {
    80.0
}

pub const MIN_DAYS_FONT_SIZE: f32 = 16.0;
pub const MAX_DAYS_FONT_SIZE: f32 = 512.0;

const fn default_use_default_title_bg() -> bool {
    true
}

const fn default_use_default_title_fg() -> bool {
    true
}

const fn default_use_default_body_bg() -> bool {
    true
}

const fn default_use_default_days_fg() -> bool {
    true
}

/// Core persisted information for each countdown card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountdownCardState {
    pub id: CountdownCardId,
    pub event_id: Option<i64>,
    pub event_title: String,
    pub start_at: DateTime<Local>,
    /// The original event start time (for display in tooltip)
    #[serde(default)]
    pub event_start: Option<DateTime<Local>>,
    /// The original event end time (for display in tooltip)
    #[serde(default)]
    pub event_end: Option<DateTime<Local>>,
    pub title_override: Option<String>,
    #[serde(default)]
    pub auto_title_override: bool,
    pub geometry: CountdownCardGeometry,
    /// Only applies when this card has its own desktop window.
    #[serde(default)]
    pub cards_only: bool,
    pub visuals: CountdownCardVisuals,
    pub last_computed_days: Option<i64>,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub event_color: Option<RgbaColor>,
    /// Tracks the last warning state to detect transitions
    #[serde(default)]
    pub last_warning_state: Option<CountdownWarningState>,
    /// Last time a notification was sent for this card
    #[serde(default)]
    pub last_notification_time: Option<DateTime<Local>>,
    /// Auto-dismiss configuration for this card
    #[serde(default)]
    pub auto_dismiss: CountdownAutoDismissConfig,
    /// Category this card belongs to (defaults to General / 1)
    #[serde(default = "default_category_id")]
    pub category_id: CountdownCategoryId,
}

fn default_category_id() -> CountdownCategoryId {
    CountdownCategoryId(DEFAULT_CATEGORY_ID)
}

impl CountdownCardState {
    /// Returns the title that should be rendered.
    pub fn effective_title(&self) -> &str {
        self.title_override.as_deref().unwrap_or(&self.event_title)
    }

    /// Updates the cached `last_computed_days` value.
    pub fn record_days_remaining(&mut self, days: i64) {
        self.last_computed_days = Some(days);
    }

    /// Calculate days remaining relative to now.
    pub fn compute_days_remaining(&self, now: DateTime<Local>) -> i64 {
        let start_date = self.start_at.date_naive();
        let today = now.date_naive();
        (start_date - today).num_days().max(0)
    }

    /// Calculate the current warning state based on time remaining and thresholds.
    pub fn warning_state(
        &self,
        now: DateTime<Local>,
        thresholds: &WarningThresholds,
    ) -> CountdownWarningState {
        let remaining = self.start_at.signed_duration_since(now);

        if remaining.num_seconds() <= 0 {
            CountdownWarningState::Starting
        } else if remaining.num_minutes() <= thresholds.critical_minutes as i64 {
            CountdownWarningState::Critical
        } else if remaining.num_hours() <= thresholds.imminent_hours as i64 {
            CountdownWarningState::Imminent
        } else if remaining.num_hours() <= thresholds.approaching_hours as i64 {
            CountdownWarningState::Approaching
        } else {
            CountdownWarningState::Normal
        }
    }

    /// Check if this card should be auto-dismissed based on current time.
    pub fn should_auto_dismiss(&self, now: DateTime<Local>) -> bool {
        if !self.auto_dismiss.enabled {
            return false;
        }

        let remaining = self.start_at.signed_duration_since(now);
        let seconds_past_start = -remaining.num_seconds();

        if self.auto_dismiss.on_event_start
            && seconds_past_start >= self.auto_dismiss.delay_seconds as i64
        {
            return true;
        }

        if self.auto_dismiss.on_event_end {
            if let Some(event_end) = self.event_end {
                let seconds_past_end = now.signed_duration_since(event_end).num_seconds();
                if seconds_past_end >= self.auto_dismiss.delay_seconds as i64 {
                    return true;
                }
            }
        }

        false
    }
}

/// Display mode for countdown cards
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CountdownDisplayMode {
    /// Each card in its own separate window
    #[default]
    IndividualWindows,
    /// All cards in a single container window
    Container,
    /// Cards grouped by category, each category in its own container
    CategoryContainers,
}

/// Sort mode for cards within a container or category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ContainerSortMode {
    /// Sort by event start date (earliest first)
    #[default]
    Date,
    /// User-defined manual ordering via drag-and-drop
    Manual,
}

/// Unique identifier for countdown categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CountdownCategoryId(pub i64);

/// The default category ID (seeded as "General").
pub const DEFAULT_CATEGORY_ID: i64 = 1;

/// Unique identifier for card visual templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CountdownCardTemplateId(pub i64);

/// The default template ID (seeded as "Default").
pub const DEFAULT_TEMPLATE_ID: i64 = 1;

/// A reusable card visual template that defines colours, fonts, and card
/// dimensions.  Categories reference templates by ID; cards inherit
/// visuals through their category's template (falling back to the global
/// defaults when no template is set).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountdownCardTemplate {
    pub id: CountdownCardTemplateId,
    pub name: String,
    /// Visual settings carried by this template.
    #[serde(default)]
    pub visuals: CountdownCardVisuals,
    /// Default card width for new cards using this template.
    #[serde(default = "default_category_card_width")]
    pub default_card_width: f32,
    /// Default card height for new cards using this template.
    #[serde(default = "default_category_card_height")]
    pub default_card_height: f32,
}

impl Default for CountdownCardTemplate {
    fn default() -> Self {
        Self {
            id: CountdownCardTemplateId(DEFAULT_TEMPLATE_ID),
            name: "Default".to_string(),
            visuals: CountdownCardVisuals::default(),
            default_card_width: default_category_card_width(),
            default_card_height: default_category_card_height(),
        }
    }
}

/// Layout orientation for cards within a container.
///
/// Persisted per-category so users can lock a container to portrait or
/// landscape regardless of its current aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LayoutOrientation {
    /// Automatically choose based on container aspect ratio (legacy behaviour).
    #[default]
    Auto,
    /// Cards stacked vertically (portrait / tall container).
    Portrait,
    /// Cards arranged horizontally (landscape / wide container).
    Landscape,
}

/// A user-defined category for grouping countdown cards into containers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountdownCategory {
    pub id: CountdownCategoryId,
    pub name: String,
    /// Display ordering (lower = first)
    pub display_order: i32,
    /// Container geometry for this category in CategoryContainers mode
    #[serde(default)]
    pub container_geometry: Option<CountdownCardGeometry>,
    /// Hide the window frame and background for this category alone.
    #[serde(default)]
    pub cards_only: bool,

    // -- Template-based visual inheritance --
    /// Optional template that supplies visual defaults for cards in this
    /// category.  `None` means "use global defaults" (equivalent to the
    /// old `use_global_defaults = true`).
    #[serde(default)]
    pub template_id: Option<CountdownCardTemplateId>,

    /// Layout orientation override for this category's container.
    #[serde(default)]
    pub orientation: LayoutOrientation,

    // -- Legacy fields kept for migration / backwards compatibility --
    // These are populated when loading old data and converted to a template
    // on first save.  New code should not write to them.
    /// **Deprecated** — use `template_id` instead.
    #[serde(default)]
    pub visual_defaults: CountdownCardVisuals,
    /// **Deprecated** — default card width; moved to template.
    #[serde(default = "default_category_card_width")]
    pub default_card_width: f32,
    /// **Deprecated** — default card height; moved to template.
    #[serde(default = "default_category_card_height")]
    pub default_card_height: f32,
    /// **Deprecated** — replaced by `template_id == None`.
    #[serde(default = "default_use_global_defaults")]
    pub use_global_defaults: bool,

    /// Whether the container for this category is collapsed (title bar only)
    #[serde(default)]
    pub is_collapsed: bool,
    /// Sort mode for cards within this category's container
    #[serde(default)]
    pub sort_mode: ContainerSortMode,
}

fn default_category_card_width() -> f32 {
    120.0
}

fn default_category_card_height() -> f32 {
    110.0
}

fn default_use_global_defaults() -> bool {
    true
}

impl Default for CountdownCategory {
    fn default() -> Self {
        Self {
            id: CountdownCategoryId(DEFAULT_CATEGORY_ID),
            name: "General".to_string(),
            display_order: 0,
            container_geometry: None,
            cards_only: false,
            template_id: None,
            orientation: LayoutOrientation::default(),
            visual_defaults: CountdownCardVisuals::default(),
            default_card_width: default_category_card_width(),
            default_card_height: default_category_card_height(),
            use_global_defaults: true,
            is_collapsed: false,
            sort_mode: ContainerSortMode::default(),
        }
    }
}

/// Serializable container for persisting card state between sessions.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CountdownPersistedState {
    pub next_id: u64,
    pub cards: Vec<CountdownCardState>,
    #[serde(default = "default_visuals")]
    pub visual_defaults: CountdownCardVisuals,
    #[serde(default)]
    pub app_window_geometry: Option<CountdownCardGeometry>,
    #[serde(default)]
    pub app_window_maximized: bool,
    #[serde(default)]
    pub app_window_minimized: bool,
    /// Global notification configuration
    #[serde(default)]
    pub notification_config: CountdownNotificationConfig,
    /// Default auto-dismiss configuration for new cards
    #[serde(default)]
    pub auto_dismiss_defaults: CountdownAutoDismissConfig,
    /// Display mode for countdown cards (Individual Windows or Container)
    #[serde(default)]
    pub display_mode: CountdownDisplayMode,
    /// One preference for the toolbar in every category window.
    #[serde(default)]
    pub category_toolbars_hidden: bool,
    /// Cards only in the combined window, independent of category windows.
    #[serde(default)]
    pub container_cards_only: bool,
    /// Container window geometry (position and size)
    #[serde(default)]
    pub container_geometry: Option<CountdownCardGeometry>,
    /// Manual card ordering for container mode (list of card IDs)
    #[serde(default)]
    pub card_order: Vec<CountdownCardId>,
    /// User-defined categories for grouping cards
    #[serde(default)]
    pub categories: Vec<CountdownCategory>,
    /// Reusable card visual templates
    #[serde(default)]
    pub templates: Vec<CountdownCardTemplate>,
}

pub(crate) fn default_visuals() -> CountdownCardVisuals {
    CountdownCardVisuals::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn sample_card(now: chrono::DateTime<Local>) -> CountdownCardState {
        CountdownCardState {
            id: CountdownCardId(1),
            event_id: Some(1),
            event_title: "Sample".to_string(),
            start_at: now,
            event_start: Some(now),
            event_end: None,
            title_override: None,
            auto_title_override: false,
            cards_only: false,
            geometry: CountdownCardGeometry {
                x: 0.0,
                y: 0.0,
                width: 120.0,
                height: 110.0,
            },
            visuals: CountdownCardVisuals::default(),
            last_computed_days: None,
            comment: None,
            event_color: None,
            last_warning_state: None,
            last_notification_time: None,
            auto_dismiss: CountdownAutoDismissConfig::default(),
            category_id: CountdownCategoryId(DEFAULT_CATEGORY_ID),
        }
    }

    #[test]
    fn test_countdown_display_mode_default() {
        let mode = CountdownDisplayMode::default();
        assert_eq!(mode, CountdownDisplayMode::IndividualWindows);
    }

    #[test]
    fn auto_dismiss_triggers_on_event_end_when_enabled() {
        let now = Local::now();
        let mut card = sample_card(now - Duration::minutes(30));
        card.event_end = Some(now - Duration::seconds(20));
        card.auto_dismiss.enabled = true;
        card.auto_dismiss.on_event_start = false;
        card.auto_dismiss.on_event_end = true;
        card.auto_dismiss.delay_seconds = 10;

        assert!(card.should_auto_dismiss(now));
    }

    #[test]
    fn auto_dismiss_on_event_end_requires_end_timestamp() {
        let now = Local::now();
        let mut card = sample_card(now - Duration::minutes(30));
        card.auto_dismiss.enabled = true;
        card.auto_dismiss.on_event_start = false;
        card.auto_dismiss.on_event_end = true;
        card.auto_dismiss.delay_seconds = 10;

        assert!(!card.should_auto_dismiss(now));
    }

    #[test]
    fn test_countdown_display_mode_serialization() {
        // Test IndividualWindows serialization
        let individual = CountdownDisplayMode::IndividualWindows;
        let json = serde_json::to_string(&individual).unwrap();
        let deserialized: CountdownDisplayMode = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, CountdownDisplayMode::IndividualWindows);

        // Test Container serialization
        let container = CountdownDisplayMode::Container;
        let json = serde_json::to_string(&container).unwrap();
        let deserialized: CountdownDisplayMode = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, CountdownDisplayMode::Container);

        // Test CategoryContainers serialization
        let category = CountdownDisplayMode::CategoryContainers;
        let json = serde_json::to_string(&category).unwrap();
        let deserialized: CountdownDisplayMode = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, CountdownDisplayMode::CategoryContainers);
    }

    #[test]
    fn test_persisted_state_defaults_to_individual_windows() {
        let state = CountdownPersistedState::default();
        assert_eq!(state.display_mode, CountdownDisplayMode::IndividualWindows);
    }

    #[test]
    fn test_persisted_state_serialization_with_display_mode() {
        let state = CountdownPersistedState {
            display_mode: CountdownDisplayMode::Container,
            next_id: 42,
            ..CountdownPersistedState::default()
        };

        // Serialize
        let json = serde_json::to_string(&state).unwrap();

        // Deserialize
        let deserialized: CountdownPersistedState = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.display_mode, CountdownDisplayMode::Container);
        assert_eq!(deserialized.next_id, 42);
    }

    #[test]
    fn test_persisted_state_backward_compatibility() {
        // Test that default() provides IndividualWindows
        let state = CountdownPersistedState::default();
        assert_eq!(state.display_mode, CountdownDisplayMode::IndividualWindows);
    }

    #[test]
    fn test_container_geometry_defaults_to_none() {
        let state = CountdownPersistedState::default();
        assert_eq!(state.container_geometry, None);
    }

    #[test]
    fn test_card_order_defaults_to_empty() {
        let state = CountdownPersistedState::default();
        assert!(state.card_order.is_empty());
    }

    #[test]
    fn test_container_geometry_serialization() {
        let state = CountdownPersistedState {
            container_geometry: Some(CountdownCardGeometry {
                x: 100.0,
                y: 200.0,
                width: 800.0,
                height: 600.0,
            }),
            ..CountdownPersistedState::default()
        };

        // Serialize
        let json = serde_json::to_string(&state).unwrap();

        // Deserialize
        let deserialized: CountdownPersistedState = serde_json::from_str(&json).unwrap();
        assert!(deserialized.container_geometry.is_some());
        let geom = deserialized.container_geometry.unwrap();
        assert_eq!(geom.x, 100.0);
        assert_eq!(geom.y, 200.0);
        assert_eq!(geom.width, 800.0);
        assert_eq!(geom.height, 600.0);
    }

    #[test]
    fn test_card_order_serialization() {
        let state = CountdownPersistedState {
            card_order: vec![CountdownCardId(1), CountdownCardId(3), CountdownCardId(2)],
            ..CountdownPersistedState::default()
        };

        // Serialize
        let json = serde_json::to_string(&state).unwrap();

        // Deserialize
        let deserialized: CountdownPersistedState = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.card_order.len(), 3);
        assert_eq!(deserialized.card_order[0], CountdownCardId(1));
        assert_eq!(deserialized.card_order[1], CountdownCardId(3));
        assert_eq!(deserialized.card_order[2], CountdownCardId(2));
    }

    #[test]
    fn test_countdown_category_default() {
        let cat = CountdownCategory::default();
        assert_eq!(cat.id, CountdownCategoryId(DEFAULT_CATEGORY_ID));
        assert_eq!(cat.name, "General");
        assert_eq!(cat.display_order, 0);
        assert!(cat.use_global_defaults);
        assert!(cat.container_geometry.is_none());
    }

    #[test]
    fn test_countdown_category_serialization() {
        let cat = CountdownCategory {
            id: CountdownCategoryId(2),
            name: "Cruises".to_string(),
            display_order: 1,
            cards_only: true,
            container_geometry: Some(CountdownCardGeometry {
                x: 50.0,
                y: 100.0,
                width: 600.0,
                height: 400.0,
            }),
            visual_defaults: CountdownCardVisuals::default(),
            default_card_width: 150.0,
            default_card_height: 130.0,
            use_global_defaults: false,
            is_collapsed: false,
            sort_mode: ContainerSortMode::Manual,
            template_id: None,
            orientation: LayoutOrientation::Auto,
        };

        let json = serde_json::to_string(&cat).unwrap();
        let deserialized: CountdownCategory = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.id, CountdownCategoryId(2));
        assert_eq!(deserialized.name, "Cruises");
        assert!(deserialized.cards_only);
        assert_eq!(deserialized.display_order, 1);
        assert!(!deserialized.use_global_defaults);
        assert!(deserialized.container_geometry.is_some());
    }

    #[test]
    fn test_persisted_state_categories_default_empty() {
        let state = CountdownPersistedState::default();
        assert!(state.categories.is_empty());
    }
}
