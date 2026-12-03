//! Small wrappers around the browser features the shop uses. Each one fails
//! quietly, so the shop still works where storage or the clipboard is blocked.

use std::task::Poll;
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

/// Loads a small text file from the site, such as /prices.json. None if it's
/// missing, the server answers with an error, or a step takes longer than
/// `wait_ms`.
pub async fn fetch_text(address: &str, wait_ms: i32) -> Option<String> {
    let window = web_sys::window()?;
    let response = within(&window, window.fetch_with_str(address), wait_ms).await?;
    let response: web_sys::Response = response.dyn_into().ok()?;
    if !response.ok() {
        return None;
    }
    within(&window, response.text().ok()?, wait_ms)
        .await?
        .as_string()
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

/// Waits for both, letting them run side by side, so two files load in the
/// time of the slower one.
pub async fn both<A: Future, B: Future>(first: A, second: B) -> (A::Output, B::Output) {
    let (mut first, mut second) = (std::pin::pin!(first), std::pin::pin!(second));
    let (mut first_out, mut second_out) = (None, None);
    std::future::poll_fn(move |cx| {
        if first_out.is_none()
            && let Poll::Ready(out) = first.as_mut().poll(cx)
        {
            first_out = Some(out);
        }
        if second_out.is_none()
            && let Poll::Ready(out) = second.as_mut().poll(cx)
        {
            second_out = Some(out);
        }
        match (first_out.take(), second_out.take()) {
            (Some(a), Some(b)) => Poll::Ready((a, b)),
            // Not both yet: keep whichever is done for next time.
            (a, b) => {
                first_out = a;
                second_out = b;
                Poll::Pending
            }
        }
    })
    .await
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
    let changed = Closure::<dyn Fn()>::new(changed);
    let observer = web_sys::ResizeObserver::new(changed.as_ref().unchecked_ref()).ok()?;
    observer.observe(&element);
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

pub fn prefers_reduced_motion() -> bool {
    media_matches("(prefers-reduced-motion: reduce)")
}

/// Unselects whatever words are selected on the page.
pub fn clear_selection() {
    if let Some(selection) = web_sys::window().and_then(|w| w.get_selection().ok().flatten()) {
        let _ = selection.remove_all_ranges();
    }
}

#[cfg(test)]
mod tests {
    use super::both;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    /// Ready on its second poll, like a file that takes a moment to load.
    struct Later {
        value: u8,
        polled: bool,
    }

    impl Future for Later {
        type Output = u8;
        fn poll(mut self: std::pin::Pin<&mut Self>, _: &mut Context) -> Poll<u8> {
            if self.polled {
                Poll::Ready(self.value)
            } else {
                self.polled = true;
                Poll::Pending
            }
        }
    }

    #[test]
    fn both_waits_for_the_slower_one() {
        let mut cx = Context::from_waker(Waker::noop());
        let mut quick = pin!(both(async { 1 }, std::future::ready("two")));
        assert_eq!(quick.as_mut().poll(&mut cx), Poll::Ready((1, "two")));

        // std's ready() panics if it's polled again once done, so this also
        // checks that a finished one is left alone.
        let later = Later {
            value: 7,
            polled: false,
        };
        let mut slow = pin!(both(std::future::ready("one"), later));
        assert_eq!(slow.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(slow.as_mut().poll(&mut cx), Poll::Ready(("one", 7)));
    }
}
