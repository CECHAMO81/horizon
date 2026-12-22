//! The third-party sign-in form, on the owner gate and in Settings: a Yggdrasil service
//! (LittleSkin, Ely.by, or a URL), its username and password. The sign-in itself runs on a
//! background thread (`SignIn::start_yggdrasil`), and the account it adds plays Horizon and, with
//! authlib-injector, Minecraft: Java Edition (`backend::java_game`).
use super::*;
use horizon_launcher::yggdrasil;

pub(super) struct ThirdParty {
    pub(super) open: bool,
    pub(super) service: line_edit::LineEdit,
    pub(super) username: line_edit::LineEdit,
    pub(super) password: line_edit::LineEdit,
    pub(super) focus: Vec<FocusHandle>,
    pub(super) focused: Option<usize>,
    pub(super) error: Option<String>,
}

impl ThirdParty {
    pub(super) fn new(cx: &mut Context<Launcher>) -> Self {
        Self {
            open: false,
            service: line_edit::LineEdit::new(String::new(), 256, 40),
            username: line_edit::LineEdit::new(String::new(), 128, 40),
            password: line_edit::LineEdit::new(String::new(), 256, 40),
            focus: vec![cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
            focused: None,
            error: None,
        }
    }

    /// Hides the form and forgets the password, as closing it does.
    pub(super) fn close(&mut self) {
        self.open = false;
        self.error = None;
        self.password = line_edit::LineEdit::new(String::new(), 256, 40);
    }

    /// Fills in the service and username of an account signing in again.
    pub(super) fn prefill(&mut self, service: &str, username: &str) {
        self.service.set(service.to_owned());
        self.username.set(username.to_owned());
        self.password = line_edit::LineEdit::new(String::new(), 256, 40);
        self.error = None;
    }

    /// Hides it and forgets everything, after a sign-in worked.
    pub(super) fn clear(&mut self) {
        self.service = line_edit::LineEdit::new(String::new(), 256, 40);
        self.username = line_edit::LineEdit::new(String::new(), 128, 40);
        self.password = line_edit::LineEdit::new(String::new(), 256, 40);
        self.error = None;
        self.open = false;
    }
}

impl Launcher {
    /// The form's fields, the button that signs in and the one that closes it. `wide` fills the
    /// owner gate's card; Settings gives it the row's width.
    pub(super) fn third_party_form(&self, cx: &mut Context<Self>, wide: bool) -> Div {
        let t = self.theme;
        let mut form = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(wide, |d| d.w_full())
            .child(text(theme::CAPTION).text_color(t.muted).child(tr(
                "authlib-injector service (LittleSkin, Ely.by, or a URL)",
            )))
            .child(self.third_party_field(0, tr("littleskin, ely.by, or a URL"), false, cx))
            .child(self.third_party_field(1, tr("Username or email"), false, cx))
            .child(self.third_party_field(2, tr("Password"), true, cx));
        if let Some(error) = &self.third_party.error {
            form = form.child(
                div()
                    .text_color(t.danger)
                    .text_size(px(theme::CAPTION.px))
                    .child(error.clone()),
            );
        }
        let busy = matches!(
            self.sign_in_state,
            Some(SignInState::Starting | SignInState::Code(_) | SignInState::Working(_))
        );
        let sign_in = button("third-party-sign-in", "Sign in", Kind::Primary, &t).on_click(
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.submit_third_party(cx);
                cx.notify();
            }),
        );
        form.child(
            div()
                .flex()
                .gap(px(8.))
                .child(if busy { disabled(sign_in) } else { sign_in })
                .child(
                    button("third-party-cancel", "Cancel", Kind::Ghost, &t).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            // A sign-in under way stops with the form; a finished one just clears
                            // its message.
                            if this.sign_in_third_party.is_some() {
                                if let Some(sign_in) = this.sign_in.take() {
                                    sign_in.cancel();
                                }
                                this.sign_in_state = None;
                                this.sign_in_third_party = None;
                            }
                            this.third_party.close();
                            cx.notify();
                        },
                    )),
                ),
        )
    }

    fn third_party_field(
        &self,
        i: usize,
        placeholder: &'static str,
        mask: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = self.theme;
        let focused = self.third_party.focused == Some(i);
        let input = match i {
            0 => &self.third_party.service,
            1 => &self.third_party.username,
            _ => &self.third_party.password,
        };
        let base = if t.glass {
            crate::glass_ui::field(focused, false)
        } else {
            div()
                .flex()
                .items_center()
                .w_full()
                .h(px(theme::FIELD))
                .px(px(12.))
                .overflow_hidden()
                .rounded(px(theme::RADIUS))
                .border_1()
                .border_color(if focused { t.accent } else { t.rule })
                .bg(t.surface)
                .text_size(px(theme::UI.px))
        };
        let field = base
            .id(SharedString::from(format!("third-party-{i}")))
            .track_focus(&self.third_party.focus[i])
            .when(t.glass, |d| d.w_full())
            .cursor_text()
            .child(line_edit::content(
                input,
                &t,
                focused,
                false,
                mask,
                placeholder,
            ))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.focus(&this.third_party.focus[i], cx);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                let input = match i {
                    0 => &mut this.third_party.service,
                    1 => &mut this.third_party.username,
                    _ => &mut this.third_party.password,
                };
                match line_edit::handle(input, ev, cx) {
                    line_edit::Key::Enter => this.submit_third_party(cx),
                    line_edit::Key::Escape => window.blur(cx),
                    line_edit::Key::Pass => return,
                    _ => {}
                }
                cx.stop_propagation();
                cx.notify();
            }));
        line_edit::mouse(field, cx, move |this| match i {
            0 => &mut this.third_party.service,
            1 => &mut this.third_party.username,
            _ => &mut this.third_party.password,
        })
    }

    /// Signs in with what the form holds, or says what is missing. The password is forgotten as
    /// soon as the request starts; the sign-in's answer shows on the owner gate or in Settings.
    pub(super) fn submit_third_party(&mut self, cx: &mut Context<Self>) {
        let service = self.third_party.service.text().trim().to_owned();
        let username = self.third_party.username.text().trim().to_owned();
        let password = self.third_party.password.text().to_owned();
        if service.is_empty() {
            self.third_party.error =
                Some(tr("Enter a third-party service: littleskin, ely.by, or its URL.").into());
            return;
        }
        let service = match yggdrasil::normalize_service(&service) {
            Ok(service) => service,
            Err(e) => {
                self.third_party.error = Some(e);
                return;
            }
        };
        if username.is_empty() {
            self.third_party.error = Some(tr("Enter the username or email of the account.").into());
            return;
        }
        if password.is_empty() {
            self.third_party.error = Some(tr("Enter the password of the account.").into());
            return;
        }
        self.third_party.error = None;
        self.third_party.password = line_edit::LineEdit::new(String::new(), 256, 40);
        self.start_yggdrasil_sign_in(service, username, password);
        cx.notify();
    }
}
