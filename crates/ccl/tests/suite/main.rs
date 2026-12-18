//! All integration tests in one binary: one link instead of one per file.

mod accessibility;
mod app_events;
mod app_lifecycle;
mod binding;
mod binding_lists;
mod binding_live;
mod cell_units;
mod chrome_look;
mod clipboard;
mod codedoc;
mod codeedit;
mod components;
mod containers;
mod control_regressions;
mod core_component_tree;
mod core_events;
mod core_focus;
mod core_geometry;
mod core_regressions;
mod core_rfm_streaming;
mod core_shortcuts_actions;
mod core_support;
mod ctl_buttons_labels;
mod ctl_grid;
mod ctl_lists;
mod ctl_page_control;
mod ctl_spin_edit;
mod ctl_storage;
mod ctl_support;
mod ctl_text_fitting;
mod ctl_validators;
mod dashboard_grids;
mod dashboard_values;
mod db;
mod db_async;
mod db_connections;
mod db_controls;
mod db_datasets;
mod db_engine_bridge;
mod db_export;
mod db_fetch;
mod db_firedac_move;
mod db_firedac_sql;
mod db_location;
mod db_pool;
mod db_server_features;
mod db_servers;
mod db_sqlite_transactions;
mod db_support;
mod db_types;
mod db_updates;
mod db_wave1;
mod dialogs;
mod dotnet_hooks;
mod dpi;
mod edits;
mod events_forms;
mod fault;
mod flame_graph;
mod focus_cues_and_hover;
mod frames;
mod framework;
mod graphics;
#[cfg(feature = "graph-view")]
mod graphview;
mod hooks;
mod i18n;
mod icons;
mod indicators;
mod layout;
mod layout_golden;
mod layout_strategies;
mod lists;
mod look_tokens;
mod macros;
mod mdi;
mod media_anim;
#[cfg(feature = "lottie")]
mod media_lottie;
#[cfg(feature = "media-player")]
mod media_player;
mod menu_bar_visibility;
mod menus_grids_dialogs;
mod methods;
mod modern_look;
mod net_async;
mod net_commands;
mod net_controls;
mod net_lifecycle;
mod net_logview;
mod net_notify;
mod net_settings;
mod ownerdraw;
mod printing;
mod property_api;
mod propgrid;
mod reflect_rfm;
mod ribbon;
mod sample_names;
mod storage;
mod style_design;
mod styles;
mod text_widgetset;
mod thread_component;
mod transitions;
mod tray;
#[cfg(all(feature = "tui", feature = "code-editor"))]
mod tui_code_editor_cursor;
#[cfg(all(feature = "tui", feature = "terminal"))]
mod tui_terminal;
mod us_spelling;
mod validation;
mod validators;
#[cfg(feature = "avatar")]
mod web_avatar;
#[cfg(feature = "badge")]
mod web_badge;
#[cfg(feature = "breadcrumb")]
mod web_breadcrumb;
#[cfg(feature = "chip")]
mod web_chip;
#[cfg(feature = "command-palette")]
mod web_command_palette;
#[cfg(feature = "empty-state")]
mod web_empty_state;
#[cfg(feature = "rating")]
mod web_rating;
#[cfg(feature = "skeleton")]
mod web_skeleton;
#[cfg(feature = "stepper")]
mod web_stepper;
