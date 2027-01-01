//! The "Claude" tab: on/off, pairing, opening Claude Code and watching the link.
use super::{Link, Phase, Request, Step, is_paired, remember_enabled};
use crate::{SendView, bytes, i18n::{decimal, moment, tr}};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, alert::Alert, button::*, h_flex, switch::Switch, v_flex};
use gpui_kit::{prelude::FluentBuilder as _, *};
use hdmi_data_link::limits::Window as Limit;
use std::{collections::VecDeque, path::Path, sync::{Arc, atomic::Ordering::Relaxed}, time::{Instant, SystemTime}};

#[derive(Default)]
pub struct Panel {
    pub link: Option<Arc<Link>>,
    error: Option<SharedString>,
    /// Speed samples: time, bytes sent, bytes received.
    samples: VecDeque<(Instant, u64, u64)>,
}

impl Panel {
    pub fn sample(&mut self) {
        let Some(l) = &self.link else { return };
        self.samples.push_back((Instant::now(), l.down.load(Relaxed), l.up.load(Relaxed)));
        while self.samples.len() > 4 { self.samples.pop_front(); }
    }

    /// Bytes per second over the last 3 seconds or so: (sent, received).
    fn rates(&self) -> (f64, f64) {
        let (Some(a), Some(b)) = (self.samples.front(), self.samples.back()) else { return (0.0, 0.0) };
        let s = b.0.duration_since(a.0).as_secs_f64();
        if s < 0.5 { return (0.0, 0.0); }
        ((b.1 - a.1) as f64 / s, (b.2 - a.2) as f64 / s)
    }

    /// Dot colour and short text for the title bar.
    pub fn badge(&self, cx: &App) -> Option<(Hsla, SharedString)> {
        let m = self.link.as_ref()?.monitor();
        Some(match &m.phase {
            _ if m.card_error.is_some() => (cx.theme().danger, tr("Claude: error")),
            Phase::Connected(n) if !n.is_empty() => {
                if m.requests.iter().any(|r| r.took.is_none()) { (cx.theme().success, tr("Claude: replying")) } else { (cx.theme().success, tr("Claude: ready")) }
            }
            Phase::Connected(_) => (cx.theme().warning, tr("Claude: no network")),
            Phase::Connecting => (cx.theme().warning, tr("Claude: connecting")),
            Phase::Pairing(_) => (cx.theme().warning, tr("Claude: pairing")),
        })
    }
}

impl SendView {
    pub fn enable_claude(&mut self, on: bool, pair: bool, cx: &mut Context<Self>) {
        let p = &mut self.claude;
        p.error = None;
        p.samples.clear();
        if let Some(old) = p.link.take() { old.stop(); }
        if on {
            match Link::start(pair) {
                Ok(l) => p.link = Some(l),
                Err(e) => p.error = Some(tr(&e)),
            }
        }
        self.output.set_claude(self.claude.link.clone());
        remember_enabled(self.claude.link.is_some());
        cx.notify();
    }

    fn open_claude(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(port) = self.claude.link.as_ref().map(|l| l.port) else { return };
        if let Some(dir) = crate::settings::get().claude_folder.filter(|d| d.is_dir()) {
            self.claude.error = launch(&dir, port).err().map(|e| tr!("Could not open Claude Code: {}", e));
            return cx.notify();
        }
        let folder = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr("Open Claude Code here").into()) });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = folder.await && let Some(dir) = paths.first() {
                let r = launch(dir, port);
                this.update(cx, |this, cx| {
                    this.claude.error = r.err().map(|e| tr!("Could not open Claude Code: {}", e).into());
                    cx.notify();
                }).ok();
            }
        })
        .detach();
    }

    pub fn render_claude(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.claude.link.is_some();
        let muted = cx.theme().muted_foreground;
        v_flex()
            .size_full()
            .gap_4()
            .child(
                h_flex()
                    .justify_between()
                    .gap_4()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(tr("Claude Code over HDMI")))
                            .child(div().w_full().text_sm().text_color(muted).child(tr("Only Claude Code uses the phone's network. Other apps keep using this PC's network."))),
                    )
                    .child(div().flex_none().pr_1().child(Switch::new("claude-on").checked(on).accessibility_label(tr("Turn on Claude Code over HDMI")).on_click(cx.listener(|this, on: &bool, _, cx| this.enable_claude(*on, false, cx))))),
            )
            .when_some(self.claude.error.clone(), |this, e| this.child(Alert::error("claude-error", e)))
            .map(|this| match &self.claude.link {
                None => this.child(
                    v_flex().flex_1().items_center().justify_center().text_sm().text_color(muted)
                        .child(if is_paired() { tr("Turn on the switch to start.") } else { tr("Turn on the switch and follow the steps to pair with your phone.") }),
                ),
                Some(l) => this.child(self.render_link(l, cx)),
            })
    }

    fn render_link(&self, link: &Arc<Link>, cx: &mut Context<Self>) -> AnyElement {
        let m = link.monitor();
        let muted = cx.theme().muted_foreground;
        if let Phase::Pairing(code) = &m.phase {
            let error = m.card_error.as_deref().map(tr);
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_4()
                .when_some(error, |this, e| this.child(Alert::error("card-error", e)))
                .map(|this| match code {
                    None => this
                        .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(tr("Looking for a phone to pair with")))
                        .child(div().text_sm().text_color(muted).child(tr("Plug the card into the phone and open the HDMI Data app."))),
                    Some((code, here)) => this
                        .child(div().text_sm().text_color(muted).child(tr("Compare this code with the one on the phone")))
                        .child(div().text_3xl().font_weight(FontWeight::BOLD).text_color(cx.theme().primary).child(code.clone()))
                        .child(if *here {
                            div().text_sm().text_color(muted).child(tr("Waiting for you to confirm on the phone")).into_any_element()
                        } else {
                            let l = link.clone();
                            Button::new("same").primary().large().label(tr("The codes match")).on_click(move |_, _, _| l.confirm_pairing()).into_any_element()
                        })
                        .child(div().text_sm().text_color(muted).child(tr("If the codes differ, turn off the switch and try again."))),
                })
                .into_any_element();
        }
        let ready = matches!(&m.phase, Phase::Connected(n) if !n.is_empty()) && m.card_error.is_none();
        let (dot, text) = match (&m.card_error, &m.phase) {
            (Some(e), _) => (cx.theme().danger, tr(e)),
            (_, Phase::Connected(n)) if n.is_empty() => (cx.theme().warning, tr("The phone does not allow Claude to use its network, or the chosen network is unavailable").into()),
            (_, Phase::Connected(n)) => (cx.theme().success, tr!("Connected, the phone is using {}", tr(n))),
            _ => (cx.theme().warning, tr("Looking for the phone. Open the HDMI Data app on it.").into()),
        };
        let (down, up) = self.claude.rates();
        let busy = m.requests.iter().filter(|r| r.took.is_none()).count();
        let latency = m.round_trip.map_or("–".into(), |t| format!("{} ms", t.as_millis()));
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_4()
            .child(h_flex().gap_2().text_sm().child(div().size_2().flex_none().rounded_full().bg(dot)).child(div().flex_1().child(text)))
            .child(
                h_flex()
                    .gap_4()
                    .child(stat(tr("Sent"), format!("{}/s", bytes(down)), tr!("{} in total", bytes(link.down.load(Relaxed) as f64)), cx))
                    .child(stat(tr("Received"), format!("{}/s", bytes(up)), tr!("{} in total", bytes(link.up.load(Relaxed) as f64)), cx))
                    .child(stat(tr("Round trip"), latency, tr("measured every 3 seconds").into(), cx))
                    .child(stat(tr("In progress"), busy.to_string(), tr!("recent requests: {}", m.requests.len()), cx)),
            )
            .when(m.limits != Default::default(), |this| this.child(
                h_flex()
                    .gap_4()
                    .children(m.limits.five_hours.map(|l| limit(tr("5-hour limit"), l, cx)))
                    .children(m.limits.seven_days.map(|l| limit(tr("7-day limit"), l, cx))),
            ))
            .child(
                h_flex()
                    .gap_3()
                    .child(Button::new("open-claude").primary().label(tr("Open Claude Code…")).disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.open_claude(window, cx))))
                    .child({
                        let line = variables(link.port).iter().map(|(k, v)| format!("$env:{k}='{v}'; ")).collect::<String>() + "claude";
                        Button::new("copy").outline().label(tr("Copy PowerShell command")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(line.clone())))
                    })
                    .child(div().flex_1())
                    .child(Button::new("pair-again").ghost().label(tr("Pair again")).on_click(cx.listener(|this, _, _, cx| this.enable_claude(true, true, cx)))),
            )
            .child(
                v_flex()
                    .id("requests")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .when(m.requests.is_empty(), |this| this.child(div().py_6().text_sm().text_color(muted).child(tr("No requests yet. Open Claude Code with the button above to start."))))
                    .children(m.requests.iter().map(|r| request(r, cx))),
            )
            .into_any_element()
    }
}

fn stat(label: SharedString, value: String, detail: SharedString, cx: &App) -> impl IntoElement {
    v_flex()
        .flex_1()
        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(label))
        .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(value))
        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(detail))
}

/// Once a window has reset, its old figure means nothing until the next reply.
fn limit(label: SharedString, l: Limit, cx: &App) -> impl IntoElement {
    let now = SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
    if l.reset <= now { return stat(label, "–".into(), tr("has reset, updates with the next reply"), cx); }
    stat(label, tr!("{}% used", format!("{:.0}", l.used)).to_string(), tr!("resets at {}", moment(l.reset, now)), cx)
}

fn request(r: &Request, cx: &App) -> impl IntoElement {
    let t = cx.theme();
    let (color, state): (Hsla, SharedString) = match &r.step {
        Step::Sending => (t.warning, tr("Sending to the phone").into()),
        Step::Waiting => (t.warning, tr("Waiting for Claude").into()),
        Step::Receiving => (t.primary, tr("Receiving the reply").into()),
        Step::Done => (t.muted_foreground, tr("Done")),
        Step::Failed(e) => (t.danger, tr(e)),
        Step::Cancelled => (t.muted_foreground, tr("Cancelled").into()),
    };
    let time = r.took.unwrap_or_else(|| r.at.elapsed().as_secs_f32());
    let first = r.first.map_or(SharedString::default(), |f| tr!(", first text after {}", secs(f)));
    v_flex()
        .id(("request", r.id as usize))
        .py_2()
        .gap_1()
        .border_b_1()
        .border_color(t.border)
        .child(
            h_flex().justify_between().gap_3().text_sm()
                .child(div().flex_1().truncate().child(r.what.clone()))
                .child(div().flex_none().max_w_1_2().truncate().text_color(color).child(state)),
        )
        .child(div().text_xs().text_color(t.muted_foreground).child(tr!("Sent {}, received {}, {}{}", bytes(r.size as f64), bytes(r.reply as f64), secs(time), first)))
}

fn secs(s: f32) -> SharedString { tr!("{} s", decimal(s as f64)) }

/// Points Claude Code at the HDMI port and stops what it would otherwise fetch from Anthropic directly:
/// telemetry, update checks and the list of claude.ai connectors.
fn variables(port: u16) -> [(&'static str, String); 3] {
    [("ANTHROPIC_BASE_URL", format!("http://127.0.0.1:{port}")), ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".into()), ("ENABLE_CLAUDEAI_MCP_SERVERS", "false".into())]
}

/// Opens a console running Claude Code. Only that window is pointed at the HDMI port.
fn launch(dir: &Path, port: u16) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new("cmd");
    for (k, _) in std::env::vars_os() {
        let n = k.to_string_lossy();
        if n.starts_with("CLAUDE") || n.starts_with("ANTHROPIC") { c.env_remove(&k); }
    }
    // `start` gives the console its own input and output, whatever this app inherited
    c.raw_arg(r#"/c start "Claude Code over HDMI" cmd /k claude"#).current_dir(dir)
        .envs(variables(port))
        .creation_flags(0x0800_0000); // CREATE_NO_WINDOW, for the short-lived outer cmd
    c.spawn().map(|_| ())
}
