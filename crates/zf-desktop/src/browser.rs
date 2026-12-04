use anyhow::{anyhow, ensure, Result};
use serde::Deserialize;
use serde_json::json;
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event_loop::{EventLoopProxy, EventLoopWindowTarget},
    platform::windows::WindowBuilderExtWindows,
    window::{Window, WindowBuilder, WindowId},
};
use url::{Host, Url};
use webview2_com::{
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED,
    NavigationCompletedEventHandler,
};
use wry::{
    NewWindowResponse, PermissionResponse, Rect, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::windows::DesktopEvent;

const TOOLBAR_URL: &str = "vesper-ui://browser/";
const TOOLBAR_ORIGIN: &str = "https://vesper-ui.browser/";
const TOOLBAR: &str = include_str!("../../../ui/browser-toolbar.html");

#[derive(Deserialize)]
pub(crate) struct BrowserOptions {
    pub locale: String,
    pub dark: bool,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Action {
    Ready,
    Go {
        address: String,
    },
    Back,
    Forward,
    Reload,
    #[serde(skip_deserializing)]
    Loading,
    #[serde(skip_deserializing)]
    Loaded {
        success: bool,
    },
}

pub(crate) struct Browser {
    page: WebView,
    toolbar: WebView,
    window: Window,
    _context: WebContext,
    status: std::cell::Cell<&'static str>,
}

impl Browser {
    pub(crate) fn new(
        target: &EventLoopWindowTarget<DesktopEvent>,
        proxy: EventLoopProxy<DesktopEvent>,
        owner: &Window,
        data: &std::path::Path,
        options: BrowserOptions,
    ) -> Result<Self> {
        use tao::platform::windows::WindowExtWindows;
        let window = WindowBuilder::new()
            .with_owner_window(owner.hwnd())
            .with_title(if options.locale == "zh-CN" {
                "Vesper · 浏览器"
            } else {
                "Vesper · Browser"
            })
            .with_inner_size(LogicalSize::new(1080.0, 740.0))
            .with_min_inner_size(LogicalSize::new(420.0, 320.0))
            .with_visible(false)
            .build(target)?;
        let id = window.id();
        let toolbar_proxy = proxy.clone();
        let localization = json!({"chinese":options.locale=="zh-CN","dark":options.dark});
        let html = TOOLBAR.replace("__VESPER_OPTIONS__", &localization.to_string());
        let mut context = WebContext::new(Some(data.join("browser-webview")));
        let toolbar = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(TOOLBAR_URL)
            .with_https_scheme(true)
            .with_additional_browser_args("")
            .with_custom_protocol("vesper-ui".into(), move |_, request| {
                let allowed =
                    request.method() == wry::http::Method::GET && request.uri() == TOOLBAR_URL;
                wry::http::Response::builder()
                    .status(if allowed { 200 } else { 404 })
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(if allowed {
                        html.as_bytes().to_vec().into()
                    } else {
                        (&[] as &[u8]).into()
                    })
                    .expect("static browser toolbar response")
            })
            .with_navigation_handler(|url| matches!(url.as_str(), TOOLBAR_URL | TOOLBAR_ORIGIN))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_default_context_menus(false)
            .with_ipc_handler(move |request| {
                if request.uri() == TOOLBAR_ORIGIN {
                    if let Ok(action) = serde_json::from_str(request.body()) {
                        let _ = toolbar_proxy.send_event(DesktopEvent::BrowserAction(id, action));
                    }
                }
            })
            .build_as_child(&window)?;
        let loading = proxy.clone();
        let page = WebViewBuilder::new_with_web_context(&mut context)
            .with_incognito(true)
            .with_additional_browser_args("")
            .with_general_autofill_enabled(false)
            .with_navigation_handler(move |url| {
                let allowed = url == "about:blank" || web_address(&url).is_ok();
                if allowed {
                    let _ = loading.send_event(DesktopEvent::BrowserAction(id, Action::Loading));
                }
                allowed
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_devtools(false)
            .with_url("about:blank")
            .build_as_child(&window)?;
        unsafe {
            let view = page.controller().CoreWebView2()?;
            view.Settings()?.SetIsWebMessageEnabled(false)?;
            let mut token = 0;
            view.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut status = Default::default();
                        let mut success = Default::default();
                        args.IsSuccess(&mut success)?;
                        let success = success.as_bool();
                        args.WebErrorStatus(&mut status)?;
                        if success || status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                            let _ = proxy.send_event(DesktopEvent::BrowserAction(
                                id,
                                Action::Loaded { success },
                            ));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        let browser = Self {
            page,
            toolbar,
            window,
            _context: context,
            status: "idle".into(),
        };
        browser.resize();
        browser.window.set_visible(true);
        Ok(browser)
    }

    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    pub(crate) fn show(&self, options: BrowserOptions) -> Result<()> {
        self.window.set_title(if options.locale == "zh-CN" {
            "Vesper · 浏览器"
        } else {
            "Vesper · Browser"
        });
        let options = json!({"chinese":options.locale=="zh-CN","dark":options.dark});
        self.toolbar
            .evaluate_script(&format!("window.configure({options})"))?;
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.set_focus();
        Ok(())
    }

    pub(crate) fn resize(&self) {
        let size = self.window.inner_size();
        let bar = (80.0 * self.window.scale_factor()).round() as u32;
        let _ = self.toolbar.set_bounds(Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(size.width, bar).into(),
        });
        let _ = self.page.set_bounds(Rect {
            position: PhysicalPosition::new(0, bar as i32).into(),
            size: PhysicalSize::new(size.width, size.height.saturating_sub(bar)).into(),
        });
    }

    pub(crate) fn action(&self, action: Action) {
        let result: Result<()> = match action {
            Action::Ready => Ok(()),
            Action::Go { address } => match web_address(&address) {
                Ok(url) => self.page.load_url(url.as_str()).map_err(Into::into),
                Err(_) => {
                    self.status.set("invalid");
                    self.update_toolbar();
                    return;
                }
            },
            Action::Back => self.page.go_back().map_err(Into::into),
            Action::Forward => self.page.go_forward().map_err(Into::into),
            Action::Reload => self.page.reload().map_err(Into::into),
            Action::Loading => {
                self.status.set("loading");
                Ok(())
            }
            Action::Loaded { success } => {
                self.status.set(if success { "idle" } else { "failed" });
                Ok(())
            }
        };
        if result.is_err() {
            self.status.set("failed");
        }
        self.update_toolbar();
    }

    fn update_toolbar(&self) {
        let address = self.page.url().ok().filter(|url| web_address(url).is_ok());
        let state = json!({
            "address":address,
            "back":self.page.can_go_back().unwrap_or(false),
            "forward":self.page.can_go_forward().unwrap_or(false),
            "status":self.status.get(),
        });
        let _ = self
            .toolbar
            .evaluate_script(&format!("window.updateBrowser({state})"));
    }
}

fn web_address(input: &str) -> Result<Url> {
    let input = input.trim();
    ensure!(
        !input.is_empty() && input.len() <= 8192 && !input.chars().any(char::is_control),
        "Invalid web address"
    );
    let url = Url::parse(input).map_err(|_| anyhow!("Invalid web address"))?;
    ensure!(
        url.username().is_empty() && url.password().is_none(),
        "Embedded credentials are disallowed"
    );
    let host = url
        .host()
        .ok_or_else(|| anyhow!("A web host is required"))?;
    let loopback = match host {
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
        Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            ensure!(
                name != "zf.workbench"
                    && !name.ends_with(".zf.workbench")
                    && name != "vesper-ui.browser",
                "Workbench origin is private"
            );
            name == "localhost"
        }
    };
    ensure!(
        url.scheme() == "https" || (url.scheme() == "http" && loopback),
        "HTTPS required"
    );
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_navigation_stays_outside_the_workbench_and_files() {
        for url in [
            "https://example.org/",
            "http://127.0.0.1:8080/",
            "http://[::1]:8080/",
        ] {
            assert!(web_address(url).is_ok(), "{url}");
        }
        for url in [
            "https://zf.workbench./",
            "https://sub.zf.workbench",
            "zf://workbench/",
            "file:///C:/",
            "http://example.org",
            "https://user:pass@example.org",
            "javascript:alert(1)",
            "https://example.org/\na",
        ] {
            assert!(web_address(url).is_err(), "{url}");
        }
    }
}
