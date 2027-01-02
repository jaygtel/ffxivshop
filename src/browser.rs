//! Small wrappers around the browser features the shop uses. Each one fails
//! quietly, so the shop still works where storage or the clipboard is blocked.

use wasm_bindgen::{JsCast, JsValue, closure::Closure};

/// The part of the address after `#`, e.g. "housing".
pub fn hash() -> String {
    web_sys::window()
        .and_then(|w| w.location().hash().ok())
        .unwrap_or_default()
        .trim_start_matches('#')
        .to_string()
}

/// Sets the part of the address after `#`, as a new history entry, so Back
/// returns to the one before. An empty value takes the `#` off altogether,
/// without moving the page: a bare `#` would send the browser to the top.
pub fn set_hash(value: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let location = window.location();
    if !value.is_empty() {
        let _ = location.set_hash(value);
        return;
    }
    // Nothing to take off. (The hash of "page/#" reads as "", so this looks
    // at the whole address.)
    if !location.href().unwrap_or_default().contains('#') {
        return;
    }
    let address = format!(
        "{}{}",
        location.pathname().unwrap_or_default(),
        location.search().unwrap_or_default()
    );
    if let Ok(history) = window.history() {
        let _ = history.push_state_with_url(&JsValue::NULL, "", Some(&address));
    }
}

pub fn set_title(title: &str) {
    if let Some(document) = web_sys::window().and_then(|w| w.document()) {
        document.set_title(title);
    }
}

/// Sets the page's canonical address (`<link rel="canonical">`), or takes it
/// away with None.
pub fn set_canonical(address: Option<&str>) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let existing = document
        .query_selector("link[rel=canonical]")
        .ok()
        .flatten();
    match (existing, address) {
        (Some(link), Some(address)) => {
            let _ = link.set_attribute("href", address);
        }
        (Some(link), None) => link.remove(),
        (None, Some(address)) => {
            let (Ok(link), Some(head)) = (document.create_element("link"), document.head()) else {
                return;
            };
            let _ = link.set_attribute("rel", "canonical");
            let _ = link.set_attribute("href", address);
            let _ = head.append_child(&link);
        }
        (None, None) => {}
    }
}

/// Reads something saved in this browser.
pub fn load(key: &str) -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(key)
        .ok()?
}

/// Saves something in this browser only.
pub fn save(key: &str, value: &str) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(key, value);
    }
}

/// Keeps `value` for this tab only, until it's taken or the tab is closed.
/// It's still there after the page loads again, which is what it's for.
pub fn keep_for_this_tab(key: &str, value: &str) {
    if let Some(storage) = web_sys::window().and_then(|w| w.session_storage().ok().flatten()) {
        let _ = storage.set_item(key, value);
    }
}

/// Takes what `keep_for_this_tab` kept, so it's only ever read once.
pub fn take_for_this_tab(key: &str) -> Option<String> {
    let storage = web_sys::window()?.session_storage().ok().flatten()?;
    let value = storage.get_item(key).ok().flatten()?;
    let _ = storage.remove_item(key);
    Some(value)
}

/// Goes back one step in the tab's history, as the browser's Back does.
pub fn back() {
    if let Some(history) = web_sys::window().and_then(|w| w.history().ok()) {
        let _ = history.back();
    }
}

/// Puts `under` into the tab's history beneath the address the tab is at, so
/// Back goes to it and not off the site. The page doesn't load again and the
/// address doesn't change. False when the browser wouldn't do it.
pub fn put_under(under: &str) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let Ok(history) = window.history() else {
        return false;
    };
    let location = window.location();
    let here = format!(
        "{}{}{}",
        location.pathname().unwrap_or_default(),
        location.search().unwrap_or_default(),
        location.hash().unwrap_or_default()
    );
    // Both steps keep what the router has stored with this one.
    let state = history.state().unwrap_or(JsValue::NULL);
    history
        .replace_state_with_url(&state, "", Some(under))
        .is_ok()
        && history.push_state_with_url(&state, "", Some(&here)).is_ok()
}

/// The site's own address, without a path: `https://aetherandallure.com`.
pub fn site() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_default()
}

/// Sends `message` to the page inside `frame`, which only gets it if that
/// page is at `origin`.
pub fn tell_frame(frame: &web_sys::HtmlIFrameElement, message: &str, origin: &str) {
    if let Some(inside) = frame.content_window() {
        let _ = inside.post_message(&JsValue::from_str(message), origin);
    }
}

/// What the page inside `frame` said to this page, if `event` is from it and
/// from `origin`, and is text. A message from anywhere else is nothing.
pub fn from_frame(
    event: &web_sys::MessageEvent,
    frame: &web_sys::HtmlIFrameElement,
    origin: &str,
) -> Option<String> {
    let inside: JsValue = frame.content_window()?.into();
    let source: JsValue = event.source()?.into();
    (event.origin() == origin && js_sys::Object::is(&source, &inside))
        .then(|| event.data().as_string())
        .flatten()
}

/// Loads the page again, at the address it's at.
pub fn reload() {
    if let Some(window) = web_sys::window() {
        let _ = window.location().reload();
    }
}

/// Reads a cookie this site has set.
pub fn cookie(name: &str) -> Option<String> {
    let cookies = html_document()?.cookie().ok()?;
    cookies.split(';').find_map(|pair| {
        let (key, value) = pair.trim().split_once('=')?;
        (key == name).then(|| value.to_string())
    })
}

/// Sets a cookie for this site that the browser deletes by itself after
/// `max_age` seconds (0 deletes it straight away). It's for the page's own
/// use: it goes along with requests to the site, but the server ignores it.
pub fn set_cookie(name: &str, value: &str, max_age: u32) {
    let Some(document) = html_document() else {
        return;
    };
    // Secure wherever the site is served over HTTPS. It's left off on plain
    // http://localhost (trunk serve), where some browsers would refuse it.
    let https = web_sys::window()
        .and_then(|w| w.location().protocol().ok())
        .is_some_and(|protocol| protocol == "https:");
    let secure = if https { "; Secure" } else { "" };
    let _ = document.set_cookie(&format!(
        "{name}={value}; Max-Age={max_age}; Path=/; SameSite=Lax{secure}"
    ));
}

/// Whether this browser keeps cookies for the site.
pub fn cookies_enabled() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    // Looked up dynamically, as web-sys doesn't have it.
    let navigator: JsValue = window.navigator().into();
    js_sys::Reflect::get(&navigator, &"cookieEnabled".into())
        .ok()
        .and_then(|enabled| enabled.as_bool())
        .unwrap_or(false)
}

/// The time now, in milliseconds since 1970.
pub fn now() -> f64 {
    js_sys::Date::now()
}

fn html_document() -> Option<web_sys::HtmlDocument> {
    web_sys::window()?.document()?.dyn_into().ok()
}

/// Copies text to the clipboard. Returns false if the browser refused, so the
/// caller can show the text for copying by hand.
pub async fn copy(text: &str) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    // Looked up dynamically so it works whether or not the browser has it.
    let navigator: JsValue = window.navigator().into();
    let Ok(clipboard) = js_sys::Reflect::get(&navigator, &"clipboard".into()) else {
        return false;
    };
    if clipboard.is_undefined() || clipboard.is_null() {
        return false;
    }
    let Some(write_text) = js_sys::Reflect::get(&clipboard, &"writeText".into())
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
    else {
        return false;
    };
    let Ok(promise) = write_text.call1(&clipboard, &JsValue::from_str(text)) else {
        return false;
    };
    match promise.dyn_into::<js_sys::Promise>() {
        Ok(promise) => wasm_bindgen_futures::JsFuture::from(promise).await.is_ok(),
        Err(_) => false,
    }
}

/// Reads an answer from the site's own server: its status and text. None if
/// it couldn't be read, such as when the visitor is offline, or no answer
/// came within `wait_ms`.
pub async fn get_text(address: &str, wait_ms: i32) -> Option<(u16, String)> {
    let window = web_sys::window()?;
    let response = within(&window, window.fetch_with_str(address), wait_ms).await?;
    let response: web_sys::Response = response.dyn_into().ok()?;
    let status = response.status();
    let text = within(&window, response.text().ok()?, wait_ms)
        .await?
        .as_string()
        .unwrap_or_default();
    Some((status, text))
}

/// Sends `json` to the site's own server, and gives back the answer's status
/// and text. None if it couldn't be sent, such as when the visitor is
/// offline, or no answer came within `wait_ms`.
pub async fn post_json(address: &str, json: &str, wait_ms: i32) -> Option<(u16, String)> {
    let window = web_sys::window()?;
    let headers = web_sys::Headers::new().ok()?;
    headers.set("Content-Type", "application/json").ok()?;
    let request = web_sys::RequestInit::new();
    request.set_method("POST");
    request.set_headers(&headers);
    request.set_body(&JsValue::from_str(json));
    let response = within(
        &window,
        window.fetch_with_str_and_init(address, &request),
        wait_ms,
    )
    .await?;
    let response: web_sys::Response = response.dyn_into().ok()?;
    let status = response.status();
    let text = within(&window, response.text().ok()?, wait_ms)
        .await?
        .as_string()
        .unwrap_or_default();
    Some((status, text))
}

/// Waits for `promise`, but no longer than `wait_ms`. None if it failed or
/// took too long.
async fn within(
    window: &web_sys::Window,
    promise: js_sys::Promise,
    wait_ms: i32,
) -> Option<JsValue> {
    let timer = js_sys::Promise::new(&mut |done, _| {
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, wait_ms);
    });
    let first = js_sys::Promise::race(&js_sys::Array::of2(&promise, &timer));
    let value = wasm_bindgen_futures::JsFuture::from(first).await.ok()?;
    // The timer finishes with nothing.
    (!value.is_undefined()).then_some(value)
}

/// Adds a `<script src=...>` to the page once.
pub fn load_script(src: &str) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let id = "external-script";
    if document.get_element_by_id(id).is_some() {
        return;
    }
    if let Ok(script) = document.create_element("script") {
        script.set_id(id);
        let _ = script.set_attribute("src", src);
        let _ = script.set_attribute("async", "");
        if let Some(head) = document.head() {
            let _ = head.append_child(&script);
        }
    }
}

/// Smoothly scrolls an element into view (instantly if the visitor prefers
/// reduced motion).
pub fn scroll_to(id: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(element) = window.document().and_then(|d| d.get_element_by_id(id)) else {
        return;
    };
    let options = web_sys::ScrollIntoViewOptions::new();
    options.set_block(web_sys::ScrollLogicalPosition::Start);
    options.set_behavior(if prefers_reduced_motion() {
        web_sys::ScrollBehavior::Instant
    } else {
        web_sys::ScrollBehavior::Smooth
    });
    element.scroll_into_view_with_scroll_into_view_options(&options);
}

/// Scrolls the page back to the top: smoothly, or instantly if the visitor
/// prefers reduced motion.
pub fn scroll_to_top() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let options = web_sys::ScrollToOptions::new();
    options.set_top(0.0);
    options.set_behavior(if prefers_reduced_motion() {
        web_sys::ScrollBehavior::Instant
    } else {
        web_sys::ScrollBehavior::Smooth
    });
    window.scroll_to_with_scroll_to_options(&options);
}

/// Takes the page straight back to the top, without gliding.
pub fn jump_to_top() {
    if let Some(window) = web_sys::window() {
        window.scroll_to_with_x_and_y(0.0, 0.0);
    }
}

/// The window's width in CSS pixels.
pub fn window_width() -> f64 {
    web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|w| w.as_f64())
        .unwrap_or(0.0)
}

/// Adds a class to the page's root (`<html>`) or takes it off, for styles
/// that reach the whole page, such as stopping it scrolling.
pub fn set_root_class(class: &str, on: bool) {
    let Some(root) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    else {
        return;
    };
    let classes = root.class_list();
    let _ = if on {
        classes.add_1(class)
    } else {
        classes.remove_1(class)
    };
}

/// Moves keyboard focus to the first element matching `selector`, without
/// scrolling to it.
pub fn focus_first(selector: &str) {
    let Some(element) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector(selector).ok().flatten())
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let options = web_sys::FocusOptions::new();
    options.set_prevent_scroll(true);
    let _ = element.focus_with_options(&options);
}

/// Whether `element` is the one holding keyboard focus.
pub fn has_focus(element: &web_sys::Element) -> bool {
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element())
        .is_some_and(|held| &held == element)
}

/// Moves keyboard focus to an element without scrolling to it, so the next
/// Tab carries on from there. The element needs a tabindex to take focus.
pub fn focus_quietly(id: &str) {
    let Some(element) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(id))
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let options = web_sys::FocusOptions::new();
    options.set_prevent_scroll(true);
    let _ = element.focus_with_options(&options);
}

/// Whether the page is scrolled down by at least the window's height, so
/// none of what showed when it opened is still on screen.
pub fn past_first_screen() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let window_height = window
        .inner_height()
        .ok()
        .and_then(|h| h.as_f64())
        .unwrap_or(0.0);
    window_height > 0.0 && window.scroll_y().unwrap_or(0.0) > window_height - 1.0
}

/// Whether the page is scrolled all the way down, give or take `slack` pixels.
pub fn at_bottom(slack: f64) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let Some(root) = window.document().and_then(|d| d.document_element()) else {
        return false;
    };
    let window_height = window
        .inner_height()
        .ok()
        .and_then(|h| h.as_f64())
        .unwrap_or(0.0);
    let scrolled = window.scroll_y().unwrap_or(0.0);
    scrolled + window_height >= f64::from(root.scroll_height()) - slack
}

/// Calls `changed` whenever the first element matching `selector` changes
/// size, and once when it starts (after the page is laid out). It keeps
/// watching for as long as the returned `SizeWatch` is kept.
pub fn watch_size(selector: &str, changed: impl Fn() + 'static) -> Option<SizeWatch> {
    let element = web_sys::window()?
        .document()?
        .query_selector(selector)
        .ok()??;
    watch_element(&element, changed)
}

/// As `watch_size`, for an element the page already holds. It needn't be in
/// the document yet: `changed` is called once it's there and has a size.
pub fn watch_element(
    element: &web_sys::Element,
    changed: impl Fn() + 'static,
) -> Option<SizeWatch> {
    let changed = Closure::<dyn Fn()>::new(changed);
    let observer = web_sys::ResizeObserver::new(changed.as_ref().unchecked_ref()).ok()?;
    observer.observe(element);
    Some(SizeWatch {
        observer,
        _changed: changed,
    })
}

/// Stops watching when dropped. See `watch_size`.
pub struct SizeWatch {
    observer: web_sys::ResizeObserver,
    _changed: Closure<dyn Fn()>,
}

impl Drop for SizeWatch {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

/// How tall the first element matching `selector` is, and how tall all
/// that's in it is, in whole pixels. The second is the greater where the
/// element cuts its contents short, which is how the page tells that it has.
pub fn heights(selector: &str) -> Option<(f64, f64)> {
    let element = web_sys::window()?
        .document()?
        .query_selector(selector)
        .ok()??;
    Some((
        f64::from(element.client_height()),
        f64::from(element.scroll_height()),
    ))
}

/// Where the first element matching `selector` is, relative to the window.
pub fn rect(selector: &str) -> Option<web_sys::DomRect> {
    let element = web_sys::window()?
        .document()?
        .query_selector(selector)
        .ok()??;
    Some(element.get_bounding_client_rect())
}

/// Whether the window matches a media query, as the stylesheet sees it.
pub fn media_matches(query: &str) -> bool {
    web_sys::window()
        .and_then(|w| w.match_media(query).ok().flatten())
        .is_some_and(|list| list.matches())
}

/// Whether the page is out of sight: in a tab behind another, or in a
/// minimised window.
pub fn page_hidden() -> bool {
    web_sys::window()
        .and_then(|w| w.document())
        .is_some_and(|document| document.hidden())
}

/// A time such as "2026-12-12T19:00:00Z", in milliseconds since 1970. None
/// if it isn't a time.
pub fn milliseconds(time: &str) -> Option<f64> {
    let milliseconds = js_sys::Date::new(&JsValue::from_str(time)).get_time();
    milliseconds.is_finite().then_some(milliseconds)
}

/// A time such as "2026-12-12T19:00:00Z", written out in the visitor's own
/// time zone, in British English like the rest of the site: "Saturday 12
/// December at 19:00 GMT", or just the day with `day_only`.
pub fn local_time(time: &str, day_only: bool) -> Option<String> {
    milliseconds(time)?;
    let date = js_sys::Date::new(&JsValue::from_str(time));
    let options = js_sys::Object::new();
    let set = |name: &str, value: &str| {
        let _ = js_sys::Reflect::set(
            &options,
            &JsValue::from_str(name),
            &JsValue::from_str(value),
        );
    };
    set("weekday", "long");
    set("day", "numeric");
    set("month", "long");
    if !day_only {
        set("hour", "2-digit");
        set("minute", "2-digit");
        set("timeZoneName", "short");
    }
    date.to_locale_string("en-GB", &options).as_string()
}

pub fn prefers_reduced_motion() -> bool {
    media_matches("(prefers-reduced-motion: reduce)")
}

/// Unselects whatever words are selected on the page.
pub fn clear_selection() {
    if let Some(selection) = web_sys::window().and_then(|w| w.get_selection().ok().flatten()) {
        let _ = selection.remove_all_ranges();
    }
}
