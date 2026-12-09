use gtk::prelude::*;
use gwtore::store;
use std::cell::{Cell, RefCell};
use std::ffi::CString;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{self, TryRecvError};
use std::time::Duration;

#[link(name = "fontconfig")]
unsafe extern "C" {
    fn FcInit() -> libc::c_int;
    fn FcConfigGetCurrent() -> *mut libc::c_void;
    fn FcConfigAppFontAddFile(config: *mut libc::c_void, file: *const u8) -> libc::c_int;
}

const STORE_CSS: &str = r#"
window.store-window {
  background-color: #F2F2F2;
  color: #111111;
  font-family: "Noto Sans", "Sans";
}
.sidebar {
  background-color: #E9E9E9;
  border-right: 1px solid #D6D6D6;
}
.details-panel {
  background-color: #FFFFFF;
  border: 1px solid #D6D6D6;
}
.muted { color: #555555; }
.micro { color: #555555; font-size: 10px; }
.field-label {
  color: #555555;
  font-size: 10px;
  font-weight: bold;
}
.field-value { color: #111111; }
.checksum {
  color: #333333;
  font-family: "Noto Sans Mono", "Monospace";
  font-size: 10px;
}
button.nav-button {
  background-color: transparent;
  background-image: none;
  border: 1px solid transparent;
  border-radius: 2px;
  color: #111111;
  padding: 8px 10px;
}
button.nav-button:hover,
button.filter-button:hover,
button.secondary-action:hover {
  background-color: #E5E5E5;
}
button.nav-button.active {
  background-color: #E60012;
  background-image: none;
  border-color: #E60012;
  color: #FFFFFF;
}
button.primary-action {
  background-color: #E60012;
  background-image: none;
  border: 1px solid #E60012;
  border-radius: 2px;
  color: #FFFFFF;
  padding: 8px 12px;
  font-weight: bold;
}
button.primary-action:hover {
  background-color: #C90010;
  background-image: none;
}
button.primary-action:focus {
  background-color: #E60012;
  background-image: none;
  color: #FFFFFF;
}
label.page-title {
  color: #111111;
  font-family: "Roboto Condensed", "Noto Sans", "Sans";
  font-size: 24px;
  font-weight: bold;
}
label.section-title {
  color: #111111;
  font-size: 16px;
  font-weight: bold;
}
label.row-title { color: #111111; font-weight: bold; }
label.empty-title {
  color: #111111;
  font-size: 16px;
  font-weight: bold;
}
button.secondary-action,
button.filter-button {
  background-color: #FFFFFF;
  background-image: none;
  border: 1px solid #B8B8B8;
  border-radius: 2px;
  color: #111111;
  padding: 7px 10px;
}
button.secondary-action:focus {
  background-color: #FFFFFF;
  background-image: none;
  color: #111111;
}
combobox,
combobox button {
  background-color: #FFFFFF;
  background-image: none;
  border: 1px solid #B8B8B8;
  border-radius: 2px;
  color: #111111;
}
combobox arrow { color: #111111; }
button:focus,
entry:focus,
combobox:focus {
  border-color: #E60012;
}
frame.release-index {
  background-color: #FFFFFF;
  border: 1px solid #B8B8B8;
}
.index-heading {
  background-color: #E8E8E8;
  border-bottom: 1px solid #C8C8C8;
  color: #222222;
  font-size: 11px;
  font-weight: bold;
  padding: 8px 10px;
}
list {
  background-color: #FFFFFF;
  color: #111111;
}
list row {
  background-color: #FFFFFF;
  background-image: none;
  color: #111111;
}
list row:hover {
  background-color: #F4F4F4;
  background-image: none;
}
.release-row { border-bottom: 1px solid #E0E0E0; }
list row:selected {
  background-color: #FCE9E9;
  background-image: none;
  border: 1px solid #E60012;
  color: #111111;
}
.state-tag {
  color: #C4000E;
  font-size: 10px;
  font-weight: bold;
}
.status-message {
  color: #333333;
  font-size: 11px;
}
entry {
  background-color: #FFFFFF;
  border: 1px solid #B8B8B8;
  border-radius: 2px;
  padding: 8px;
}
"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CatalogFilter {
    All,
    Installed,
    Updates,
}

#[derive(Clone)]
enum CatalogState {
    Loading,
    Ready,
    Failed(String),
}

#[derive(Clone)]
struct BrowseWidgets {
    root: gtk::Box,
    heading: gtk::Label,
    count: gtk::Label,
    search: gtk::Entry,
    filter: gtk::ComboBoxText,
    refresh: gtk::Button,
    index_frame: gtk::Frame,
    list: gtk::ListBox,
    scrolled: gtk::ScrolledWindow,
    empty: gtk::Box,
    empty_heading: gtk::Label,
    empty_message: gtk::Label,
    empty_action: gtk::Button,
}

#[derive(Clone)]
struct DetailWidgets {
    selected: Rc<RefCell<Option<store::StoreGame>>>,
    placeholder: gtk::Box,
    content: gtk::Box,
    name: gtk::Label,
    id: gtk::Label,
    description: gtk::Label,
    tags: gtk::Label,
    version: gtk::Label,
    checksum: gtk::Label,
    state: gtk::Label,
    preview: gtk::Button,
    source: gtk::Button,
    install: gtk::Button,
    update: gtk::Button,
    use_wallpaper: gtk::Button,
}

fn main() {
    if let Err(error) = register_display_font() {
        eprintln!("gwtore-store: {error}");
    }
    let app = gtk::Application::new(Some("org.gwtore.Store"), gio::ApplicationFlags::NON_UNIQUE);
    app.connect_activate(build_window);
    app.run();
}

fn register_display_font() -> Result<(), String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/roboto-condensed-latin.woff2");
    let font_path = CString::new(path.to_string_lossy().as_bytes())
        .map_err(|error| format!("invalid bundled display font path: {error}"))?;

    if unsafe { FcInit() } == 0 {
        return Err("initialize Fontconfig for bundled display font".into());
    }
    let config = unsafe { FcConfigGetCurrent() };
    if config.is_null() || unsafe { FcConfigAppFontAddFile(config, font_path.as_ptr().cast()) } == 0
    {
        return Err(format!(
            "register bundled display font at {}",
            path.display()
        ));
    }
    Ok(())
}

fn build_window(app: &gtk::Application) {
    install_theme();

    let window = gtk::ApplicationWindow::new(app);
    window.set_title("gwtore Store");
    window.set_default_size(1200, 760);
    window.set_position(gtk::WindowPosition::Center);
    window.style_context().add_class("store-window");

    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 5);
    sidebar.set_size_request(205, -1);
    sidebar.set_margin_top(22);
    sidebar.set_margin_bottom(18);
    sidebar.set_margin_start(16);
    sidebar.set_margin_end(14);
    sidebar.style_context().add_class("sidebar");

    let brand = label("gwtore / Store", "brand");
    brand.set_margin_bottom(3);
    let caption = label("WALLPAPER RELEASES", "micro");
    caption.set_margin_bottom(22);
    sidebar.pack_start(&brand, false, false, 0);
    sidebar.pack_start(&caption, false, false, 0);

    let browse_nav = nav_button("Browse");
    let installed_nav = nav_button("Installed");
    let submit_nav = nav_button("Submit a game");
    sidebar.pack_start(&browse_nav, false, false, 0);
    sidebar.pack_start(&installed_nav, false, false, 0);
    sidebar.pack_start(&submit_nav, false, false, 0);
    sidebar.pack_end(&label("CURATED CATALOG", "micro"), false, false, 8);

    let center = gtk::Box::new(gtk::Orientation::Vertical, 0);
    center.set_hexpand(true);
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::None);
    let browse = build_browse_page();
    let (submit_page, submit_url, submit_action) = build_submit_page();
    stack.add_named(&browse.root, "browse");
    stack.add_named(&submit_page, "submit");
    center.pack_start(&stack, true, true, 0);

    let status = label("", "status-message");
    status.set_line_wrap(true);
    status.set_margin_start(24);
    status.set_margin_end(24);
    status.set_margin_top(7);
    status.set_margin_bottom(10);
    center.pack_end(&status, false, false, 0);

    let details = build_details_panel();
    details.0.set_size_request(310, -1);
    details.0.set_margin_top(20);
    details.0.set_margin_bottom(20);
    details.0.set_margin_start(12);
    details.0.set_margin_end(20);
    details.0.style_context().add_class("details-panel");

    root.pack_start(&sidebar, false, false, 0);
    root.pack_start(&center, true, true, 0);
    root.pack_start(&details.0, false, false, 0);
    window.add(&root);

    let responsive_sidebar = sidebar.clone();
    let responsive_details = details.0.clone();
    let compact_layout = Rc::new(Cell::new(false));
    window.connect_size_allocate(move |_, allocation| {
        let compact = allocation.width() < 1100;
        if compact_layout.replace(compact) != compact {
            if compact {
                responsive_sidebar.set_size_request(170, -1);
                responsive_sidebar.set_margin_start(12);
                responsive_sidebar.set_margin_end(10);
                responsive_details.set_size_request(250, -1);
                responsive_details.set_margin_start(8);
                responsive_details.set_margin_end(10);
            } else {
                responsive_sidebar.set_size_request(205, -1);
                responsive_sidebar.set_margin_start(16);
                responsive_sidebar.set_margin_end(14);
                responsive_details.set_size_request(310, -1);
                responsive_details.set_margin_start(12);
                responsive_details.set_margin_end(20);
            }
        }
    });

    let games = Rc::new(RefCell::new(Vec::<store::StoreGame>::new()));
    let visible_games = Rc::new(RefCell::new(Vec::<store::StoreGame>::new()));
    let filter_state = Rc::new(Cell::new(CatalogFilter::All));
    let catalog_state = Rc::new(RefCell::new(CatalogState::Loading));
    let source = store::default_catalog_source();
    let details = details.1;

    let reload: Rc<dyn Fn(bool)> = {
        let games = Rc::clone(&games);
        let visible_games = Rc::clone(&visible_games);
        let filter_state = Rc::clone(&filter_state);
        let catalog_state = Rc::clone(&catalog_state);
        let browse = browse.clone();
        let details = details.clone();
        let status = status.clone();
        let source = source.clone();
        Rc::new(move |announce| {
            *catalog_state.borrow_mut() = CatalogState::Loading;
            if announce {
                status.set_text("Loading the curated catalog...");
                details.selected.borrow_mut().take();
                render_details(&details, None);
            }
            render_catalog(
                &browse,
                &games.borrow(),
                &visible_games,
                filter_state.get(),
                &browse.search.text(),
                &catalog_state.borrow(),
            );

            let source = source.clone();
            let games = Rc::clone(&games);
            let visible_games = Rc::clone(&visible_games);
            let filter_state = Rc::clone(&filter_state);
            let catalog_state = Rc::clone(&catalog_state);
            let browse = browse.clone();
            let details = details.clone();
            let status = status.clone();
            run_background(
                move || {
                    let mut games = store::catalog_games(&source)?;
                    let built_in = store::built_in_game()?;
                    if games.iter().any(|game| game.id == built_in.id) {
                        return Err(format!(
                            "catalog reuses reserved built-in ID {}",
                            built_in.id
                        ));
                    }
                    games.push(built_in);
                    Ok(games)
                },
                move |result| {
                    match result {
                        Ok(entries) => {
                            *games.borrow_mut() = entries;
                            *catalog_state.borrow_mut() = CatalogState::Ready;
                            if announce {
                                status.set_text("");
                            }
                        }
                        Err(error) => {
                            match store::built_in_game() {
                                Ok(built_in) => *games.borrow_mut() = vec![built_in],
                                Err(built_in_error) => {
                                    *games.borrow_mut() = Vec::new();
                                    status.set_text(&format!(
                                        "Catalog failed: {error}; built-in wallpaper failed: {built_in_error}"
                                    ));
                                }
                            }
                            *catalog_state.borrow_mut() = CatalogState::Failed(error.clone());
                            if !games.borrow().is_empty() {
                                status.set_text(&format!(
                                    "Catalog could not load: {error}. The built-in wallpaper is still available."
                                ));
                            } else {
                                status.set_text(&format!("Catalog could not load: {error}"));
                            }
                        }
                    }
                    let selected = details.selected.borrow().as_ref().and_then(|current| {
                        games
                            .borrow()
                            .iter()
                            .find(|game| game.id == current.id)
                            .cloned()
                    });
                    render_details(&details, selected);
                    render_catalog(
                        &browse,
                        &games.borrow(),
                        &visible_games,
                        filter_state.get(),
                        &browse.search.text(),
                        &catalog_state.borrow(),
                    );
                },
            );
        })
    };

    let nav_buttons = [
        weak_button(&browse_nav),
        weak_button(&installed_nav),
        weak_button(&submit_nav),
    ];
    set_active_nav(&nav_buttons, 0);

    let apply_filter: Rc<dyn Fn(CatalogFilter)> = {
        let games = Rc::clone(&games);
        let visible_games = Rc::clone(&visible_games);
        let filter_state = Rc::clone(&filter_state);
        let catalog_state = Rc::clone(&catalog_state);
        let browse = browse.clone();
        let details = details.clone();
        let status = status.clone();
        Rc::new(move |filter| {
            filter_state.set(filter);
            status.set_text("");
            details.selected.borrow_mut().take();
            render_details(&details, None);
            browse.list.unselect_all();
            render_catalog(
                &browse,
                &games.borrow(),
                &visible_games,
                filter,
                &browse.search.text(),
                &catalog_state.borrow(),
            );
        })
    };

    {
        let stack = stack.clone();
        let apply_filter = Rc::clone(&apply_filter);
        let nav_buttons = nav_buttons.clone();
        let browse = browse.clone();
        browse_nav.connect_clicked(move |_| {
            stack.set_visible_child_name("browse");
            browse.filter.set_active_id(Some("all"));
            apply_filter(CatalogFilter::All);
            set_active_nav(&nav_buttons, 0);
        });
    }
    {
        let stack = stack.clone();
        let apply_filter = Rc::clone(&apply_filter);
        let nav_buttons = nav_buttons.clone();
        let browse = browse.clone();
        installed_nav.connect_clicked(move |_| {
            stack.set_visible_child_name("browse");
            browse.filter.set_active_id(Some("installed"));
            apply_filter(CatalogFilter::Installed);
            set_active_nav(&nav_buttons, 1);
        });
    }
    {
        let stack = stack.clone();
        let nav_buttons = nav_buttons.clone();
        submit_nav.connect_clicked(move |_| {
            stack.set_visible_child_name("submit");
            set_active_nav(&nav_buttons, 2);
        });
    }

    {
        let apply_filter = Rc::clone(&apply_filter);
        browse.filter.connect_changed(move |filter| {
            let selected = match filter.active_id().as_deref() {
                Some("installed") => CatalogFilter::Installed,
                Some("updates") => CatalogFilter::Updates,
                _ => CatalogFilter::All,
            };
            apply_filter(selected);
        });
    }
    {
        let games = Rc::clone(&games);
        let visible_games = Rc::clone(&visible_games);
        let filter_state = Rc::clone(&filter_state);
        let catalog_state = Rc::clone(&catalog_state);
        let browse = browse.clone();
        let details = details.clone();
        let status = status.clone();
        let search_entry = browse.search.clone();
        search_entry.connect_changed(move |search| {
            status.set_text("");
            details.selected.borrow_mut().take();
            render_details(&details, None);
            browse.list.unselect_all();
            render_catalog(
                &browse,
                &games.borrow(),
                &visible_games,
                filter_state.get(),
                &search.text(),
                &catalog_state.borrow(),
            );
        });
    }
    {
        let visible_games = Rc::clone(&visible_games);
        let details = details.clone();
        let status = status.clone();
        browse.list.connect_row_selected(move |_, row| {
            let selected =
                row.and_then(|row| visible_games.borrow().get(row.index() as usize).cloned());
            status.set_text("");
            render_details(&details, selected);
        });
    }
    {
        let reload = Rc::clone(&reload);
        browse.refresh.connect_clicked(move |_| reload(true));
    }

    {
        let url = submit_url.clone();
        let status = status.clone();
        let weak_submit = weak_button(&submit_action);
        submit_action.connect_clicked(move |_| {
            let submitted_url = url.text().trim().to_string();
            if submitted_url.is_empty() {
                status.set_text("Enter a GitHub repository, release, or .gwp asset URL.");
                return;
            }
            if let Some(button) = weak_submit.upgrade() {
                button.set_sensitive(false);
            }
            status.set_text("Validating the package and submitting it for registry review...");
            run_background::<String, _, _>(move || store::submit_release(&submitted_url), {
                let status = status.clone();
                let url = url.clone();
                let weak_submit = weak_submit.clone();
                move |result| {
                    if let Some(button) = weak_submit.upgrade() {
                        button.set_sensitive(true);
                    }
                    match result {
                        Ok(message) => {
                            url.set_text("");
                            status.set_text(&message);
                        }
                        Err(error) => status.set_text(&format!("Submission failed: {error}")),
                    }
                }
            });
        });
    }

    wire_detail_actions(&details, &source, &status, &reload);

    {
        let games = Rc::clone(&games);
        let visible_games = Rc::clone(&visible_games);
        let filter_state = Rc::clone(&filter_state);
        let catalog_state = Rc::clone(&catalog_state);
        let browse = browse.clone();
        let stack = stack.clone();
        let apply_filter = Rc::clone(&apply_filter);
        let reload = Rc::clone(&reload);
        let search = browse.search.clone();
        let empty_action = browse.empty_action.clone();
        empty_action.connect_clicked(move |_| {
            match catalog_state.borrow().clone() {
                CatalogState::Failed(_) => reload(true),
                CatalogState::Ready
                    if filter_state.get() != CatalogFilter::All
                        || !search.text().trim().is_empty() =>
                {
                    search.set_text("");
                    apply_filter(CatalogFilter::All);
                }
                CatalogState::Ready => stack.set_visible_child_name("submit"),
                CatalogState::Loading => {}
            }
            render_catalog(
                &browse,
                &games.borrow(),
                &visible_games,
                filter_state.get(),
                &search.text(),
                &catalog_state.borrow(),
            );
        });
    }

    window.show_all();
    render_details(&details, None);
    render_catalog(
        &browse,
        &games.borrow(),
        &visible_games,
        filter_state.get(),
        &browse.search.text(),
        &catalog_state.borrow(),
    );
    reload(true);
}

fn install_theme() {
    let provider = gtk::CssProvider::new();
    if let Err(error) = provider.load_from_data(STORE_CSS.as_bytes()) {
        eprintln!("gwtore-store: load Store theme: {error}");
        return;
    }
    if let Some(screen) = gtk::gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn build_browse_page() -> BrowseWidgets {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    root.set_margin_top(22);
    root.set_margin_bottom(4);
    root.set_margin_start(24);
    root.set_margin_end(24);

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let header_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let heading = label("Browse releases", "page-title");
    let subtitle = label("Curated games for your desktop.", "muted");
    header_text.pack_start(&heading, false, false, 0);
    header_text.pack_start(&subtitle, false, false, 0);
    let count = label("Loading catalog...", "micro");
    count.set_halign(gtk::Align::End);
    let refresh = secondary_button("Refresh");
    header.pack_start(&header_text, true, true, 0);
    header.pack_start(&count, false, false, 0);
    header.pack_start(&refresh, false, false, 0);
    root.pack_start(&header, false, false, 0);

    let search = gtk::Entry::new();
    search.set_placeholder_text(Some("Search title, description, or tag"));
    search.set_activates_default(false);
    root.pack_start(&search, false, false, 0);

    let filter_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    filter_row.pack_start(&label("FILTER", "field-label"), false, false, 0);
    let filter = gtk::ComboBoxText::new();
    filter.append(Some("all"), "All releases");
    filter.append(Some("installed"), "Installed");
    filter.append(Some("updates"), "Updates");
    filter.set_active_id(Some("all"));
    filter_row.pack_start(&filter, false, false, 0);
    root.pack_start(&filter_row, false, false, 0);

    let frame = gtk::Frame::new(None);
    frame.set_shadow_type(gtk::ShadowType::In);
    frame.style_context().add_class("release-index");
    let index = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let index_heading = label("RELEASE INDEX", "index-heading");
    index.pack_start(&index_heading, false, false, 0);

    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    let scrolled = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scrolled.set_vexpand(true);
    scrolled.add(&list);

    let empty = gtk::Box::new(gtk::Orientation::Vertical, 9);
    empty.set_halign(gtk::Align::Center);
    empty.set_valign(gtk::Align::Center);
    empty.set_margin_top(32);
    empty.set_margin_bottom(32);
    empty.set_margin_start(20);
    empty.set_margin_end(20);
    let empty_heading = label("No published releases yet", "empty-title");
    empty_heading.set_halign(gtk::Align::Center);
    let empty_message = label(
        "The curated catalog is empty. Submit a GitHub release for review to add a game.",
        "muted",
    );
    empty_message.set_line_wrap(true);
    empty_message.set_justify(gtk::Justification::Center);
    empty_message.set_max_width_chars(44);
    let empty_action = primary_button("Submit a release");
    empty_action.set_halign(gtk::Align::Center);
    empty.pack_start(&empty_heading, false, false, 0);
    empty.pack_start(&empty_message, false, false, 0);
    empty.pack_start(&empty_action, false, false, 0);

    index.pack_start(&scrolled, true, true, 0);
    index.pack_start(&empty, true, true, 0);
    frame.add(&index);
    root.pack_start(&frame, true, true, 0);

    BrowseWidgets {
        root,
        heading,
        count,
        search,
        filter,
        index_frame: frame,
        list,
        scrolled,
        empty,
        empty_heading,
        empty_message,
        empty_action,
        refresh,
    }
}

fn build_submit_page() -> (gtk::Box, gtk::Entry, gtk::Button) {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 13);
    page.set_margin_top(22);
    page.set_margin_bottom(20);
    page.set_margin_start(24);
    page.set_margin_end(24);

    page.pack_start(&label("Submit a game", "page-title"), false, false, 0);
    let copy = label(
        "Send a public GitHub repository, release page, or direct .gwp asset URL for registry review.",
        "muted",
    );
    copy.set_line_wrap(true);
    page.pack_start(&copy, false, false, 0);

    let url = gtk::Entry::new();
    url.set_placeholder_text(Some("https://github.com/owner/game"));
    page.pack_start(
        &label("GitHub repository or release URL", "field-label"),
        false,
        false,
        0,
    );
    page.pack_start(&url, false, false, 0);

    let requirements = label(
        "The package is downloaded and validated before a review issue is opened. This does not publish it to the catalog. Requires curl and an authenticated GitHub CLI (gh auth login).",
        "micro",
    );
    requirements.set_line_wrap(true);
    page.pack_start(&requirements, false, false, 0);

    let submit = primary_button("Validate and submit for review");
    submit.set_halign(gtk::Align::Start);
    page.pack_start(&submit, false, false, 6);
    (page, url, submit)
}

fn build_details_panel() -> (gtk::Box, DetailWidgets) {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 10);
    panel.set_margin_top(16);
    panel.set_margin_bottom(16);
    panel.set_margin_start(16);
    panel.set_margin_end(16);

    panel.pack_start(&label("RELEASE DETAILS", "field-label"), false, false, 0);
    let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let placeholder_title = label("Select a release", "section-title");
    let placeholder_copy = label(
        "Version, preview, package checksum, and install status appear here.",
        "muted",
    );
    placeholder_copy.set_line_wrap(true);
    placeholder_copy.set_max_width_chars(32);
    placeholder.pack_start(&placeholder_title, false, false, 0);
    placeholder.pack_start(&placeholder_copy, false, false, 0);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 9);
    let name = label("", "section-title");
    name.set_line_wrap(true);
    name.set_max_width_chars(32);
    let id = label("", "micro");
    id.set_line_wrap(true);
    id.set_max_width_chars(32);
    let description = label("", "muted");
    description.set_line_wrap(true);
    description.set_max_width_chars(32);
    let tags = label("", "micro");
    tags.set_line_wrap(true);
    tags.set_max_width_chars(32);
    let version = label("", "field-value");
    let checksum = label("", "checksum");
    checksum.set_line_wrap(true);
    checksum.set_max_width_chars(32);
    checksum.set_selectable(true);
    let state = label("", "state-tag");

    content.pack_start(&name, false, false, 0);
    content.pack_start(&id, false, false, 0);
    content.pack_start(&description, false, false, 3);
    content.pack_start(&metadata_row("TAGS", &tags), false, false, 0);
    content.pack_start(&metadata_row("VERSION", &version), false, false, 0);
    content.pack_start(&metadata_row("STATUS", &state), false, false, 0);
    content.pack_start(&metadata_row("PACKAGE SHA-256", &checksum), false, false, 0);

    let preview = secondary_button("Open preview");
    let source = secondary_button("Open source");
    let install = primary_button("Install");
    let update = primary_button("Update");
    let use_wallpaper = secondary_button("Use as wallpaper");
    content.pack_start(&preview, false, false, 4);
    content.pack_start(&source, false, false, 0);
    content.pack_start(&install, false, false, 4);
    content.pack_start(&update, false, false, 4);
    content.pack_start(&use_wallpaper, false, false, 0);

    panel.pack_start(&placeholder, false, false, 0);
    panel.pack_start(&content, true, true, 0);

    let widgets = DetailWidgets {
        selected: Rc::new(RefCell::new(None)),
        placeholder,
        content,
        name,
        id,
        description,
        tags,
        version,
        checksum,
        state,
        preview,
        source,
        install,
        update,
        use_wallpaper,
    };
    (panel, widgets)
}

fn wire_detail_actions(
    details: &DetailWidgets,
    catalog_source: &str,
    status: &gtk::Label,
    reload: &Rc<dyn Fn(bool)>,
) {
    {
        let selected = Rc::clone(&details.selected);
        let source = catalog_source.to_string();
        let status = status.clone();
        let weak = weak_button(&details.preview);
        details.preview.connect_clicked(move |_| {
            let Some(game) = selected.borrow().clone() else {
                return;
            };
            set_busy(&weak, true);
            status.set_text("Opening preview...");
            let source = source.clone();
            run_background(move || store::open_preview(&source, &game.id), {
                let status = status.clone();
                let weak = weak.clone();
                move |result| {
                    set_busy(&weak, false);
                    set_operation_status(&status, "Preview failed", result);
                }
            });
        });
    }
    {
        let selected = Rc::clone(&details.selected);
        let source = catalog_source.to_string();
        let status = status.clone();
        let weak = weak_button(&details.source);
        details.source.connect_clicked(move |_| {
            let Some(game) = selected.borrow().clone() else {
                return;
            };
            set_busy(&weak, true);
            status.set_text("Opening source...");
            let source = source.clone();
            run_background(move || store::open_source(&source, &game.id), {
                let status = status.clone();
                let weak = weak.clone();
                move |result| {
                    set_busy(&weak, false);
                    set_operation_status(&status, "Source link failed", result);
                }
            });
        });
    }
    {
        let selected = Rc::clone(&details.selected);
        let source = catalog_source.to_string();
        let status = status.clone();
        let reload = Rc::clone(reload);
        let weak = weak_button(&details.install);
        details.install.connect_clicked(move |_| {
            let Some(game) = selected.borrow().clone() else {
                return;
            };
            let name = game.name.clone();
            let id = game.id.clone();
            set_busy(&weak, true);
            status.set_text(&format!("Installing {name}..."));
            let source = source.clone();
            let reload = Rc::clone(&reload);
            run_background(move || store::install_catalog_game(&source, &id), {
                let status = status.clone();
                let weak = weak.clone();
                move |result| {
                    set_busy(&weak, false);
                    let succeeded = result.is_ok();
                    set_operation_status(&status, "Install failed", result);
                    if succeeded {
                        reload(false);
                    }
                }
            });
        });
    }
    {
        let selected = Rc::clone(&details.selected);
        let source = catalog_source.to_string();
        let status = status.clone();
        let reload = Rc::clone(reload);
        let weak = weak_button(&details.update);
        details.update.connect_clicked(move |_| {
            let Some(game) = selected.borrow().clone() else {
                return;
            };
            let name = game.name.clone();
            let id = game.id.clone();
            set_busy(&weak, true);
            status.set_text(&format!("Updating {name}..."));
            let source = source.clone();
            let reload = Rc::clone(&reload);
            run_background(move || store::update_catalog_game(&source, &id), {
                let status = status.clone();
                let weak = weak.clone();
                move |result| {
                    set_busy(&weak, false);
                    let succeeded = result.is_ok();
                    set_operation_status(&status, "Update failed", result);
                    if succeeded {
                        reload(false);
                    }
                }
            });
        });
    }
    {
        let selected = Rc::clone(&details.selected);
        let status = status.clone();
        let weak = weak_button(&details.use_wallpaper);
        details.use_wallpaper.connect_clicked(move |_| {
            let Some(game) = selected.borrow().clone() else {
                return;
            };
            let name = game.name.clone();
            let id = game.id.clone();
            let built_in = game.built_in;
            set_busy(&weak, true);
            status.set_text(&format!("Switching wallpaper to {name}..."));
            run_background(
                move || {
                    if built_in {
                        gwtore::daemon::apply_builtin_wallpaper()
                    } else {
                        gwtore::daemon::apply_installed_wallpaper(&id)
                    }
                },
                {
                    let status = status.clone();
                    let weak = weak.clone();
                    move |result| {
                        set_busy(&weak, false);
                        let succeeded = result.is_ok();
                        set_operation_status(&status, "Could not switch wallpaper", result);
                        if succeeded {
                            status.set_text(&format!("{name} is now running as your wallpaper."));
                        }
                    }
                },
            );
        });
    }
}

fn render_catalog(
    browse: &BrowseWidgets,
    games: &[store::StoreGame],
    visible_games: &Rc<RefCell<Vec<store::StoreGame>>>,
    filter: CatalogFilter,
    query: &str,
    state: &CatalogState,
) {
    for child in browse.list.children() {
        browse.list.remove(&child);
    }
    let matching: Vec<_> = games
        .iter()
        .filter(|game| store::matches_query(game, query))
        .filter(|game| match filter {
            CatalogFilter::All => true,
            CatalogFilter::Installed => game.installed_version.is_some(),
            CatalogFilter::Updates => game.status() == "update available",
        })
        .cloned()
        .collect();
    *visible_games.borrow_mut() = matching.clone();
    let published_count = games.iter().filter(|game| !game.built_in).count();
    browse.count.set_text(&format!(
        "{published_count} published · built-in game available"
    ));
    browse.heading.set_text(match filter {
        CatalogFilter::All => "Browse releases",
        CatalogFilter::Installed => "Installed games",
        CatalogFilter::Updates => "Updates",
    });

    match state {
        CatalogState::Loading => {
            browse.empty_heading.set_text("Loading curated catalog");
            browse
                .empty_message
                .set_text("Connecting to the release registry...");
            browse.empty_action.set_visible(false);
        }
        CatalogState::Failed(error) => {
            browse.empty_heading.set_text("Catalog could not load");
            browse
                .empty_message
                .set_text(&format!("{error}\nCheck your connection, then retry."));
            browse.empty_action.set_label("Retry catalog");
            browse.empty_action.set_visible(true);
        }
        CatalogState::Ready if matching.is_empty() => {
            if games.is_empty() && filter == CatalogFilter::All && query.trim().is_empty() {
                browse.empty_heading.set_text("No published releases yet");
                browse.empty_message.set_text(
                    "The curated catalog is empty. Submit a GitHub release for review to add a game.",
                );
                browse.empty_action.set_label("Submit a release");
                browse.empty_action.set_visible(true);
            } else {
                browse.empty_heading.set_text(if games.is_empty() {
                    "No published releases yet"
                } else {
                    "No matching releases"
                });
                browse.empty_message.set_text(
                    "Change the search or filter, or refresh the catalog to check again.",
                );
                browse.empty_action.set_label("Clear filters");
                browse.empty_action.set_visible(true);
            }
        }
        CatalogState::Ready => browse.empty_action.set_visible(false),
    }

    for game in &matching {
        browse.list.add(&game_row(game));
    }
    browse.list.show_all();
    let has_rows = !matching.is_empty() && !matches!(state, CatalogState::Loading);
    browse
        .root
        .set_child_packing(&browse.index_frame, has_rows, true, 0, gtk::PackType::Start);
    browse.scrolled.set_visible(has_rows);
    browse.empty.set_visible(!has_rows);
}

fn render_details(details: &DetailWidgets, selected: Option<store::StoreGame>) {
    *details.selected.borrow_mut() = selected.clone();
    let Some(game) = selected else {
        details.placeholder.set_visible(true);
        details.content.set_visible(false);
        return;
    };

    details.placeholder.set_visible(false);
    details.content.set_visible(true);
    details.name.set_text(&game.name);
    details.id.set_text(&game.id);
    details
        .description
        .set_text(if game.description.is_empty() {
            "No description provided."
        } else {
            &game.description
        });
    let tags = if game.tags.is_empty() {
        "None".to_string()
    } else {
        game.tags.join(", ")
    };
    details.tags.set_text(&tags);
    details.version.set_text(&game.version);
    details.checksum.set_text(if game.built_in {
        "Bundled with Gwtore"
    } else {
        &game.sha256
    });
    details.state.set_text(game.status());

    for class in ["available", "installed", "update"] {
        details.state.style_context().remove_class(class);
    }
    details
        .state
        .style_context()
        .add_class(match game.status() {
            "installed" => "installed",
            "update available" => "update",
            _ => "available",
        });

    details.preview.set_visible(game.preview_url.is_some());
    details.source.set_visible(game.source_url.is_some());
    details
        .install
        .set_visible(game.installed_version.is_none());
    details
        .update
        .set_visible(game.status() == "update available");
    details
        .use_wallpaper
        .set_visible(game.installed_version.is_some());
}

fn game_row(game: &store::StoreGame) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    row.style_context().add_class("release-row");
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    content.set_margin_top(9);
    content.set_margin_bottom(9);
    content.set_margin_start(10);
    content.set_margin_end(10);

    let identity = gtk::Box::new(gtk::Orientation::Vertical, 2);
    identity.set_hexpand(true);
    identity.pack_start(&label(&game.name, "row-title"), false, false, 0);
    identity.pack_start(&label(&game.id, "micro"), false, false, 0);
    let metadata = gtk::Box::new(gtk::Orientation::Vertical, 2);
    metadata.set_halign(gtk::Align::End);
    metadata.pack_start(
        &label(&format!("v{}", game.version), "field-value"),
        false,
        false,
        0,
    );
    metadata.pack_start(&label(game.status(), "state-tag"), false, false, 0);

    content.pack_start(&identity, true, true, 0);
    content.pack_start(&metadata, false, false, 0);
    row.add(&content);
    row.show_all();
    row
}

fn metadata_row(title: &str, value: &gtk::Label) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Vertical, 3);
    row.pack_start(&label(title, "field-label"), false, false, 0);
    row.pack_start(value, false, false, 0);
    row
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.style_context().add_class(class);
    label
}

fn nav_button(text: &str) -> gtk::Button {
    let button = gtk::Button::with_label(text);
    button.set_halign(gtk::Align::Fill);
    button.set_relief(gtk::ReliefStyle::None);
    button.style_context().add_class("nav-button");
    button
}

fn primary_button(text: &str) -> gtk::Button {
    let button = gtk::Button::with_label(text);
    button.style_context().add_class("primary-action");
    button
}

fn secondary_button(text: &str) -> gtk::Button {
    let button = gtk::Button::with_label(text);
    button.style_context().add_class("secondary-action");
    button
}

fn weak_button(button: &gtk::Button) -> glib::WeakRef<gtk::Button> {
    let weak = glib::WeakRef::new();
    weak.set(Some(button));
    weak
}

fn set_active_nav(buttons: &[glib::WeakRef<gtk::Button>], active: usize) {
    for (index, button) in buttons.iter().enumerate() {
        if let Some(button) = button.upgrade() {
            if index == active {
                button.style_context().add_class("active");
            } else {
                button.style_context().remove_class("active");
            }
        }
    }
}

fn set_busy(button: &glib::WeakRef<gtk::Button>, busy: bool) {
    if let Some(button) = button.upgrade() {
        button.set_sensitive(!busy);
    }
}

fn set_operation_status(status: &gtk::Label, failure_label: &str, result: Result<String, String>) {
    match result {
        Ok(message) => status.set_text(&message),
        Err(error) => status.set_text(&format!("{failure_label}: {error}")),
    }
}

fn run_background<T, Work, Done>(work: Work, done: Done)
where
    T: Send + 'static,
    Work: FnOnce() -> Result<T, String> + Send + 'static,
    Done: FnOnce(Result<T, String>) + 'static,
{
    let (sender, receiver) = mpsc::channel();
    if let Err(error) = std::thread::Builder::new()
        .name("gwtore-store-worker".into())
        .spawn(move || {
            let result = work();
            let _ = sender.send(result);
        })
    {
        done(Err(format!("start Store background task: {error}")));
        return;
    }

    let mut done = Some(done);
    glib::timeout_add_local(Duration::from_millis(50), move || {
        match receiver.try_recv() {
            Ok(result) => {
                if let Some(done) = done.take() {
                    done(result);
                }
                glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                if let Some(done) = done.take() {
                    done(Err("Store task ended without returning a result.".into()));
                }
                glib::ControlFlow::Break
            }
        }
    });
}
