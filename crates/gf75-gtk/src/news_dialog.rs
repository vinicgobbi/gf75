// SPDX-License-Identifier: GPL-3.0-or-later

//! Janela com as versões novas e as notas de cada uma.

use adw::prelude::*;
use gf75_core::{Block, Channel, Release, Span, Updates, Version};
use gtk::glib;

use crate::i18n::{is_portuguese, tr};

/// `ignore` recebe a versão mais nova quando o usuário não quer mais o aviso dela.
pub fn news_dialog(
    updates: &Updates,
    installed: &Version,
    channel: Channel,
    ignore: impl Fn(&Version) + 'static,
) -> adw::Dialog {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(24)
        .margin_top(12)
        .margin_bottom(24)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&introduction(installed, channel));
    for release in &updates.releases {
        content.append(&section(release));
    }

    let header = adw::HeaderBar::new();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&adw::Clamp::builder().child(&content).build())
            .build(),
    ));
    let dialog = adw::Dialog::builder()
        .title(tr("What’s New", "Novidades"))
        .content_width(480)
        .content_height(600)
        .child(&view)
        .build();

    // Já ignorada, não há o que oferecer.
    if let Some(latest) = updates.latest().filter(|_| updates.notify).cloned() {
        let skip = gtk::Button::builder()
            .label(tr("Skip This Version", "Ignorar esta versão"))
            .tooltip_text(tr(
                "The notice only comes back for a newer version",
                "O aviso só volta com uma versão mais nova",
            ))
            .halign(gtk::Align::Center)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        let weak = dialog.downgrade();
        skip.connect_clicked(move |_| {
            ignore(&latest);
            if let Some(dialog) = weak.upgrade() {
                dialog.close();
            }
        });
        view.add_bottom_bar(&skip);
    }
    dialog
}

/// Versão instalada e como atualizar.
fn introduction(installed: &Version, channel: Channel) -> gtk::Label {
    let how = match channel {
        Channel::Release => tr(
            "To update, download the new .deb or .rpm package from the release page and install it.",
            "Para atualizar, baixe o novo pacote .deb ou .rpm na página da versão e instale-o.",
        ),
        _ => tr(
            "To update, get the new source code and install it again.",
            "Para atualizar, baixe o código novo e instale de novo.",
        ),
    };
    let mut text = format!(
        "{} {installed}. {how}",
        tr("You have version", "Você tem a versão")
    );
    if !is_portuguese() {
        text.push_str(" The notes below are in Portuguese.");
    }
    let label = paragraph(&glib::markup_escape_text(&text));
    label.add_css_class("dim-label");
    label
}

fn section(release: &Release) -> gtk::Box {
    let title = gtk::Label::builder()
        .label(release.version.to_string())
        .xalign(0.0)
        .css_classes(["title-2"])
        .accessible_role(gtk::AccessibleRole::Heading)
        .build();
    let heading = gtk::Box::new(gtk::Orientation::Vertical, 0);
    heading.set_hexpand(true);
    heading.append(&title);
    if let Some(date) = release.date.as_deref().and_then(format_date) {
        heading.append(
            &gtk::Label::builder()
                .label(date)
                .xalign(0.0)
                .css_classes(["dim-label", "caption"])
                .build(),
        );
    }

    let open = gtk::Button::builder()
        .label(tr("Release Page", "Página da versão"))
        .tooltip_text(tr("Open in the browser", "Abrir no navegador"))
        .valign(gtk::Align::Center)
        .build();
    let url = release.url.clone();
    open.connect_clicked(move |button| {
        let window = button.root().and_downcast::<gtk::Window>();
        gtk::UriLauncher::new(&url).launch(window.as_ref(), gtk::gio::Cancellable::NONE, |_| {});
    });

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    top.append(&heading);
    top.append(&open);
    let section = gtk::Box::new(gtk::Orientation::Vertical, 6);
    section.append(&top);
    if release.notes.is_empty() {
        let empty = paragraph(tr(
            "No notes for this version.",
            "Esta versão não tem notas.",
        ));
        empty.add_css_class("dim-label");
        section.append(&empty);
    }
    for block in &release.notes {
        section.append(&show(block));
    }
    section
}

/// A data no formato do idioma do sistema.
fn format_date(date: &str) -> Option<glib::GString> {
    let mut parts = date.split('-').map(|part| part.parse::<i32>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    glib::DateTime::from_local(year, month, day, 0, 0, 0.0)
        .ok()?
        .format("%x")
        .ok()
}

fn show(block: &Block) -> gtk::Widget {
    match block {
        Block::Heading(text) => {
            let label = paragraph(&markup(text));
            label.add_css_class("heading");
            label.set_margin_top(6);
            label.set_accessible_role(gtk::AccessibleRole::Heading);
            label.upcast()
        }
        Block::Paragraph(text) => paragraph(&markup(text)).upcast(),
        Block::Item {
            depth,
            number,
            text,
        } => {
            let marker = gtk::Label::builder()
                .label(number.map_or_else(|| "•".to_owned(), |number| format!("{number}.")))
                .valign(gtk::Align::Start)
                .build();
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.set_margin_start(6 + 18 * i32::try_from(*depth).unwrap_or(0).min(4));
            row.append(&marker);
            row.append(&paragraph(&markup(text)));
            row.upcast()
        }
        Block::Code(code) => {
            let label = paragraph(&format!("<tt>{}</tt>", glib::markup_escape_text(code)));
            label.set_margin_start(6);
            label.upcast()
        }
    }
}

fn paragraph(markup: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(markup)
        .use_markup(true)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .hexpand(true)
        .build()
}

/// Marcação do Pango, com o texto sempre escapado.
fn markup(text: &[Span]) -> String {
    text.iter()
        .map(|span| {
            let mut markup = glib::markup_escape_text(&span.text).to_string();
            for (active, tag) in [(span.code, "tt"), (span.italic, "i"), (span.bold, "b")] {
                if active {
                    markup = format!("<{tag}>{markup}</{tag}>");
                }
            }
            match &span.link {
                Some(link) => {
                    format!(
                        r#"<a href="{}">{markup}</a>"#,
                        glib::markup_escape_text(link)
                    )
                }
                None => markup,
            }
        })
        .collect()
}

/// Destaques da versão instalada, para a janela Sobre. Vêm do metainfo, que é
/// escrito por `packaging/metainfo_release.py`.
pub fn highlights(version: &str) -> Option<String> {
    let metainfo = include_str!("../../../data/br.dev.vinicgobbi.gf75.metainfo.xml");
    read_highlights(metainfo, version, is_portuguese())
}

fn read_highlights(metainfo: &str, version: &str, portuguese: bool) -> Option<String> {
    let start = format!("<release version=\"{}\"", version.replace('-', "~"));
    let (_, release) = metainfo.split_once(&start)?;
    let (release, _) = release.split_once("</release>")?;
    let tag = if portuguese {
        "<li xml:lang=\"pt_BR\">"
    } else {
        "<li>"
    };
    let items: String = release
        .lines()
        .filter_map(|line| line.trim().strip_prefix(tag))
        .map(|item| format!("<li>{item}"))
        .collect();
    (!items.is_empty()).then(|| format!("<ul>{items}</ul>"))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn escapa_o_texto_e_os_links() {
        let span = |text: &str| Span {
            text: text.into(),
            ..Span::default()
        };
        let text = [
            Span {
                bold: true,
                italic: true,
                ..span("a<b")
            },
            Span {
                code: true,
                ..span(" & ")
            },
            Span {
                link: Some("https://a.b/?c=1&d=\"".into()),
                ..span("ver")
            },
        ];
        assert_eq!(
            markup(&text),
            "<b><i>a&lt;b</i></b><tt> &amp; </tt>\
             <a href=\"https://a.b/?c=1&amp;d=&quot;\">ver</a>"
        );
    }

    #[test]
    fn le_os_destaques_da_versao() {
        let metainfo = r#"
            <release version="0.7.0" date="2026-12-25">
              <description>
                <ul>
                  <li>One &amp; two</li>
                  <li xml:lang="pt_BR">Um &amp; dois</li>
                </ul>
              </description>
            </release>
            <release version="0.7.0~beta.1" date="2026-12-25" type="development">
                  <li>Beta</li>
            </release>
            <release version="0.6.0" date="2026-12-23">
            </release>"#;
        let read = |version, portuguese| read_highlights(metainfo, version, portuguese);
        assert_eq!(
            read("0.7.0", false).as_deref(),
            Some("<ul><li>One &amp; two</li></ul>")
        );
        assert_eq!(
            read("0.7.0", true).as_deref(),
            Some("<ul><li>Um &amp; dois</li></ul>")
        );
        assert_eq!(
            read("0.7.0-beta.1", false).as_deref(),
            Some("<ul><li>Beta</li></ul>")
        );
        assert_eq!(read("0.6.0", false), None);
        assert_eq!(read("9.9.9", false), None);
    }
}
