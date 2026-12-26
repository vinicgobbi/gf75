// SPDX-License-Identifier: GPL-3.0-or-later

//! Janela com o teclado reconhecido, a revisão dele e o que está limitado.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gf75_core::{Error, KnobMode, Revision, States, System};

use crate::i18n::{describe, describe_mismatch, tr};
use crate::update;
use crate::worker::Status;

/// Onde está explicado como relatar uma revisão, em inglês e em português.
pub const REPORT: (&str, &str) = (
    "#report-an-untested-revision",
    "/blob/main/docs/protocolo.md#relatar-uma-revis%C3%A3o-nova",
);

/// Como voltar o teclado à configuração de fábrica, sem o app.
pub fn reset_hint() -> &'static str {
    tr(
        "If the keyboard misbehaves, hold Fn + Esc for 3 seconds. The keyboard resets itself, \
         without the app: its settings are lost, and macros and remapped keys may be erased.",
        "Se o teclado se comportar mal, segure Fn + Esc por 3 segundos. O próprio teclado se \
         restaura, sem o app: a configuração é perdida, e macros e teclas remapeadas podem ser \
         apagadas.",
    )
}

/// Textos da janela, separados dela para serem conferidos sem sessão gráfica.
#[derive(Debug, PartialEq, Eq)]
struct Summary {
    model: &'static str,
    connection: &'static str,
    revision: Option<String>,
    /// Só os conhecidos, e só com o teclado lido.
    system: Option<&'static str>,
    win: Option<&'static str>,
    knob: Option<&'static str>,
    notice: Option<Notice>,
    /// Motivo de não reconhecer o teclado ou a última falha, para o relato.
    technical: Option<String>,
    /// O atalho é do F75: não vale para um teclado de outro modelo.
    reset: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct Notice {
    title: &'static str,
    text: &'static str,
    /// Se vale relatar a revisão.
    report: bool,
}

impl Summary {
    fn new(
        status: &Status,
        revision: Option<&Revision>,
        states: States,
        failure: Option<&Error>,
    ) -> Self {
        let cable = tr("USB cable", "Cabo USB");
        let only_cable = tr(
            "Identified only over the USB cable",
            "Identificado só pelo cabo USB",
        );
        let (model, connection) = match status {
            Status::Disconnected => (
                tr("No keyboard found", "Nenhum teclado encontrado"),
                tr("Not connected", "Não conectado"),
            ),
            Status::Receiver => (only_cable, tr("2.4 GHz receiver", "Receptor 2.4 GHz")),
            Status::Bluetooth => (only_cable, "Bluetooth"),
            Status::Ready(_) => ("Epomaker x Aula F75", cable),
            Status::Unrecognized(_) => {
                (tr("Not a supported F75", "Não é um F75 compatível"), cable)
            }
            // A confirmação do modelo depende da resposta do teclado.
            _ => (tr("Not confirmed yet", "Ainda não confirmado"), cable),
        };
        if let Status::Unrecognized(mismatch) = status {
            return Self {
                model,
                connection,
                revision: revision.map(usb),
                system: None,
                win: None,
                knob: None,
                notice: Some(Notice {
                    title: tr("Keyboard Not Recognized", "Teclado não reconhecido"),
                    text: tr(
                        "GF75 changed nothing on it. The preview still works, but nothing can be applied.",
                        "O GF75 não alterou nada nele. A prévia funciona, mas nada pode ser aplicado.",
                    ),
                    report: false,
                }),
                technical: Some(format!(
                    "{}: {}",
                    tr("Not recognized", "Não reconhecido"),
                    describe_mismatch(mismatch)
                )),
                reset: false,
            };
        }
        let states = match status {
            Status::Ready(_) => states,
            _ => States::default(),
        };
        Self {
            model,
            connection,
            system: states.system.map(|system| match system {
                System::Windows => "Windows",
                System::Android => "Android",
                System::Mac => "Mac",
            }),
            win: states.win_locked.map(|locked| {
                if locked {
                    tr("Locked", "Travada")
                } else {
                    tr("Unlocked", "Livre")
                }
            }),
            knob: states.knob.map(|knob| match knob {
                KnobMode::Office => tr("Office, changes the volume", "Escritório, muda o volume"),
                KnobMode::Game => tr(
                    "Gaming, changes the brightness",
                    "Jogo, muda o brilho das teclas",
                ),
            }),
            revision: revision.map(|revision| {
                let tested = if revision.known {
                    tr("tested", "testada")
                } else {
                    tr("not tested", "não testada")
                };
                format!("{} ({tested})", usb(revision))
            }),
            notice: revision
                .filter(|revision| !revision.known)
                .map(|_| Notice {
                    title: tr("Revision Not Tested", "Revisão não testada"),
                    text: tr(
                        "Only the Static effect, brightness and on/off are available. The other effects and the audio reaction stay off until someone tests this revision.",
                        "Só o efeito Estático, brilho e liga/desliga estão disponíveis. Os outros efeitos e a reação ao áudio ficam desativados até que alguém teste esta revisão.",
                    ),
                    report: true,
                }),
            technical: failure.map(|error| {
                format!(
                    "{}: {}",
                    tr("Last failure", "Última falha"),
                    describe(error)
                )
            }),
            reset: true,
        }
    }
}

fn usb(revision: &Revision) -> String {
    revision
        .usb
        .clone()
        .unwrap_or_else(|| tr("Not reported", "Não informada").into())
}

/// O que copiar para o relato, com a versão do app e a revisão do teclado.
fn report(technical: &str, revision: Option<&Revision>) -> String {
    let mut lines = vec![format!("GF75 {}", update::installed())];
    if let Some(revision) = revision {
        lines.push(format!(
            "{}: {}",
            tr("USB Revision", "Revisão USB"),
            usb(revision)
        ));
    }
    lines.push(technical.to_owned());
    lines.join("\n")
}

pub struct DetailsDialog {
    pub dialog: adw::PreferencesDialog,
    model: adw::ActionRow,
    connection: adw::ActionRow,
    revision: adw::ActionRow,
    states: adw::PreferencesGroup,
    pub system: adw::ActionRow,
    win: adw::ActionRow,
    knob: adw::ActionRow,
    pub refresh: gtk::Button,
    notice: adw::PreferencesGroup,
    text: gtk::Label,
    link: adw::PreferencesGroup,
    technical: adw::PreferencesGroup,
    technical_text: gtk::Label,
    /// Texto do botão de copiar.
    report: Rc<RefCell<String>>,
    reset: adw::PreferencesGroup,
}

impl DetailsDialog {
    pub fn new() -> Self {
        let row = |title| {
            adw::ActionRow::builder()
                .title(title)
                .use_markup(false)
                .subtitle_selectable(true)
                .css_classes(["property"])
                .build()
        };
        let model = row(tr("Model", "Modelo"));
        let connection = row(tr("Connection", "Conexão"));
        let revision = row(tr("USB Revision", "Revisão USB"));
        let keyboard = adw::PreferencesGroup::new();
        keyboard.add(&model);
        keyboard.add(&connection);
        keyboard.add(&revision);

        let state = |title, shortcut| {
            let row = row(title);
            let hint = gtk::Label::builder()
                .label(shortcut)
                .css_classes(["dim-label", "caption"])
                .build();
            row.add_suffix(&hint);
            row
        };
        let system = state(
            tr("System", "Sistema"),
            tr("Fn + W, Q or E", "Fn + W, Q ou E"),
        );
        let win = state(tr("Win Key", "Tecla Win"), "Fn + Win");
        let knob = state(
            tr("Knob Mode", "Modo do knob"),
            tr("Hold for 3 to 5 s", "Segurar por 3 a 5 s"),
        );
        let refresh = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        // Com `action_name`, o GTK reativaria o botão durante a reação ao áudio.
        refresh.connect_clicked(|button| {
            let _ = button.activate_action("win.refresh", None);
        });
        let states = adw::PreferencesGroup::builder()
            .title(tr("Keyboard State", "Estado do teclado"))
            .description(tr(
                "Can only be changed on the keyboard itself",
                "Só pode ser mudado no próprio teclado",
            ))
            .header_suffix(&refresh)
            .build();
        states.add(&system);
        states.add(&win);
        states.add(&knob);

        // Um rótulo, e não a descrição do grupo, que interpretaria marcação no
        // nome informado pelo teclado.
        let text = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .selectable(true)
            .build();
        let report = adw::ActionRow::builder()
            .title(tr(
                "How to Report This Revision",
                "Como relatar esta revisão",
            ))
            .activatable(true)
            .action_name("win.report-revision")
            .build();
        report.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
        let notice = adw::PreferencesGroup::new();
        notice.add(&text);
        // Em outro grupo, porque as linhas ficariam acima do texto.
        let link = adw::PreferencesGroup::new();
        link.add(&report);

        let technical_text = gtk::Label::builder()
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .selectable(true)
            .build();
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text(tr("Copy", "Copiar"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let technical = adw::PreferencesGroup::builder()
            .title(tr("Technical Details", "Detalhes técnicos"))
            .description(tr(
                "Include them when reporting a problem",
                "Inclua-os ao relatar um problema",
            ))
            .header_suffix(&copy)
            .build();
        technical.add(&technical_text);
        let report_text = Rc::new(RefCell::new(String::new()));

        let page = adw::PreferencesPage::new();
        page.add(&keyboard);
        page.add(&states);
        page.add(&notice);
        page.add(&link);
        page.add(&technical);
        let reset = adw::PreferencesGroup::builder()
            .description(reset_hint())
            .build();
        page.add(&reset);
        let dialog = adw::PreferencesDialog::builder()
            .title(tr("Keyboard Details", "Detalhes do teclado"))
            .build();
        dialog.add(&page);
        let (content, target) = (report_text.clone(), dialog.downgrade());
        copy.connect_clicked(move |button| {
            button.clipboard().set_text(&content.borrow());
            if let Some(dialog) = target.upgrade() {
                dialog.add_toast(adw::Toast::new(tr("Copied", "Copiado")));
            }
        });
        Self {
            dialog,
            model,
            connection,
            revision,
            states,
            system,
            win,
            knob,
            refresh,
            notice,
            text,
            link,
            technical,
            technical_text,
            report: report_text,
            reset,
        }
    }

    /// O texto que o botão de copiar usa.
    #[cfg(test)]
    pub fn copied(&self) -> String {
        self.report.borrow().clone()
    }

    /// Com a reação ao áudio nos LEDs, o teclado não é lido.
    pub fn set_reacting(&self, reacting: bool) {
        self.refresh.set_sensitive(!reacting);
        self.refresh.set_tooltip_text(Some(if reacting {
            tr(
                "Not updated while the audio reaction controls the LEDs",
                "Sem atualização enquanto a reação ao áudio controla os LEDs",
            )
        } else {
            tr("Refresh", "Atualizar")
        }));
    }

    pub fn show(
        &self,
        status: &Status,
        revision: Option<&Revision>,
        states: States,
        failure: Option<&Error>,
    ) {
        let summary = Summary::new(status, revision, states, failure);
        self.technical.set_visible(summary.technical.is_some());
        if let Some(technical) = &summary.technical {
            self.technical_text.set_label(technical);
            self.report.replace(report(technical, revision));
        }
        let rows = [
            (&self.system, summary.system),
            (&self.win, summary.win),
            (&self.knob, summary.knob),
        ];
        self.states
            .set_visible(rows.iter().any(|(_, value)| value.is_some()));
        for (row, value) in rows {
            row.set_visible(value.is_some());
            row.set_subtitle(value.unwrap_or_default());
        }
        self.model.set_subtitle(summary.model);
        self.connection.set_subtitle(summary.connection);
        self.revision.set_visible(summary.revision.is_some());
        self.revision
            .set_subtitle(&summary.revision.unwrap_or_default());
        self.reset.set_visible(summary.reset);
        self.notice.set_visible(summary.notice.is_some());
        self.link
            .set_visible(summary.notice.as_ref().is_some_and(|notice| notice.report));
        if let Some(notice) = summary.notice {
            self.notice.set_title(notice.title);
            self.text.set_label(notice.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use gf75_core::{Lighting, Mismatch};

    use super::*;

    fn revision(usb: Option<&str>, known: bool) -> Revision {
        Revision {
            usb: usb.map(Into::into),
            known,
            ..Revision::default()
        }
    }

    const KNOWN: States = States {
        system: Some(System::Mac),
        win_locked: Some(true),
        knob: Some(KnobMode::Game),
    };

    #[test]
    fn mostra_so_os_estados_conhecidos() {
        let ready = Status::Ready(Lighting::fallback());
        let summary = Summary::new(&ready, None, KNOWN, None);
        assert_eq!(summary.system, Some("Mac"));
        assert!(summary.win.is_some() && summary.knob.is_some());
        let partial = States {
            knob: None,
            ..KNOWN
        };
        assert_eq!(Summary::new(&ready, None, partial, None).knob, None);
    }

    #[test]
    fn so_confirma_o_modelo_depois_da_leitura() {
        let tested = revision(Some("1100"), true);
        let ready = Summary::new(
            &Status::Ready(Lighting::fallback()),
            Some(&tested),
            States::default(),
            None,
        );
        assert_eq!(ready.model, "Epomaker x Aula F75");
        assert!(ready.revision.unwrap().starts_with("1100 ("));
        assert_eq!(ready.notice, None);
        assert!(ready.reset);
        for status in [
            Status::Reading,
            Status::NoPermission,
            Status::Failed(Error::Ambiguous(2)),
            Status::Receiver,
            Status::Bluetooth,
            Status::Disconnected,
        ] {
            let summary = Summary::new(&status, None, KNOWN, None);
            assert_ne!(summary.model, ready.model, "{status:?}");
            assert_eq!(summary.revision, None);
            assert_eq!(summary.notice, None);
            assert_eq!(
                (summary.system, summary.win, summary.knob),
                (None, None, None)
            );
        }
    }

    #[test]
    fn revisao_nao_testada_mostra_como_relatar() {
        for usb in [None, Some("1200")] {
            let found = revision(usb, false);
            let status = Status::Ready(Lighting::fallback());
            let summary = Summary::new(&status, Some(&found), States::default(), None);
            assert!(summary.revision.is_some());
            assert!(summary.notice.unwrap().report);
        }
    }

    /// Outro modelo pode ter a mesma revisão USB, que ali não foi testada.
    #[test]
    fn teclado_nao_reconhecido_mostra_o_motivo() {
        let found = revision(Some("1100"), true);
        let mismatch = Mismatch::Product(Some("Outro".into()));
        let summary = Summary::new(&Status::Unrecognized(mismatch), Some(&found), KNOWN, None);
        assert_eq!(summary.system, None);
        assert_eq!(summary.revision.as_deref(), Some("1100"));
        assert!(!summary.reset, "o atalho é do F75");
        let notice = summary.notice.unwrap();
        assert!(!notice.text.contains("Outro") && !notice.report);
        assert!(summary.technical.unwrap().contains("Outro"));
    }

    /// Mesmo depois de o teclado voltar a responder, para dar tempo do relato.
    #[test]
    fn a_ultima_falha_vai_para_o_relato() {
        let error = Error::Hid("sem resposta".into());
        let found = revision(Some("1100"), true);
        let ready = Status::Ready(Lighting::fallback());
        let summary = Summary::new(&ready, Some(&found), KNOWN, Some(&error));
        let technical = summary.technical.unwrap();
        assert!(technical.contains("sem resposta"));
        let text = report(&technical, Some(&found));
        assert!(text.contains(env!("CARGO_PKG_VERSION")) && text.contains("1100"));
        assert!(text.ends_with(&technical));
    }
}
