// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use gf75_core::{Effect, Lighting, Mismatch, Mode, Rgb, Settings, Style};

use super::*;

fn check_last_choice() {
    let blue = Rgb::new(0x35, 0x84, 0xe4);
    let yellow = Rgb::new(0xff, 0xff, 0);
    let red = Rgb::new(0xff, 0, 0);
    let ready = |color| {
        Status::Ready(Lighting {
            mode: Mode::Fixed,
            color: Some(color),
            brightness: 9,
            custom_slot: red,
            effects: Default::default(),
        })
    };
    let choice = Change {
        style: Some(Style::Fixed),
        color: Some(blue),
        ..Change::default()
    };
    let open = || {
        let (preferences, _) = crate::settings::tests::in_memory();
        preferences.save_choice(&choice);
        let applied = Rc::new(Cell::new(None));
        let record = applied.clone();
        let content = Content::new(preferences, move |change| record.set(Some(change)));
        (content, applied)
    };

    // Teclado igual à última escolha: nada a oferecer, nem depois.
    let (content, _) = open();
    content.show(&ready(blue));
    assert!(!content.offer.is_revealed());
    content.show(&ready(yellow));
    assert!(!content.controls.has_edits());

    // Diferente: fica pronta, mas só é enviada pelo clique.
    let (content, applied) = open();
    content.show(&Status::Reading);
    content.show(&ready(yellow));
    assert!(content.offer.is_revealed());
    assert_eq!(applied.get(), None);

    // Encerrar com ela pendente pergunta antes; só "Descartar" encerra.
    let quit = Rc::new(Cell::new(0));
    for (response, expected) in [("cancel", 0), ("discard", 1)] {
        let count = quit.clone();
        let dialog = content.confirm_discard(move || count.set(count.get() + 1));
        dialog.emit_by_name::<()>("response", &[&response]);
        assert_eq!(quit.get(), expected, "{response}");
    }

    content.controls.apply_action().activate(None);
    assert_eq!(applied.get(), Some(choice));
    // Só o sucesso é anunciado, e uma vez.
    content.show(&Status::ApplyFailed(Error::Hid("falha".into())));
    content.show(&ready(yellow));
    assert!(content.announced.borrow().is_empty());
    content.controls.apply_action().activate(None);
    content.show(&ready(blue));
    content.show(&ready(blue));
    assert_eq!(content.announced.borrow().len(), 1);
    assert!(!content.offer.is_revealed());

    // "Manter atual" descarta e esquece.
    let (content, applied) = open();
    content.show(&ready(yellow));
    content.offer.emit_by_name::<()>("button-clicked", &[]);
    assert!(!content.controls.has_edits());
    assert!(!content.offer.is_revealed());
    assert_eq!(content.preferences.choice(), Change::default());
    assert_eq!(applied.get(), None);

    // "Descartar" também volta ao teclado e esquece a última escolha.
    let (content, applied) = open();
    content.show(&ready(yellow));
    content.controls.discard_action().activate(None);
    assert!(!content.controls.has_edits());
    assert!(!content.offer.is_revealed());
    assert_eq!(content.preferences.choice(), Change::default());
    assert_eq!(applied.get(), None);

    // Com a cor do sistema ligada, ela vale no lugar da última cor.
    let (preferences, _) = crate::settings::tests::in_memory();
    preferences.save_choice(&choice);
    preferences.set_sync(true);
    let content = Content::new(preferences, |_| {});
    content.show(&ready(yellow));
    assert!(content.offer.is_revealed());
    content.set_accent(Accent::Available(yellow));
    assert!(!content.controls.has_edits());
    assert!(!content.offer.is_revealed());
    assert!(content.preferences.sync());
}

fn check_offline() {
    let blue = Rgb::new(0x35, 0x84, 0xe4);
    let lighting = Lighting {
        mode: Mode::Fixed,
        color: Some(blue),
        brightness: 9,
        custom_slot: blue,
        effects: Default::default(),
    };
    let open = |preferences: crate::settings::Preferences| {
        let sent = Rc::new(Cell::new(0));
        let record = sent.clone();
        let content = Content::new(preferences, move |_| record.set(record.get() + 1));
        (content, sent)
    };

    // Sem o teclado, os controles e a prévia aparecem no lugar de uma página.
    let (preferences, _) = crate::settings::tests::in_memory();
    let (content, sent) = open(preferences.clone());
    let page = content.stack.clone().upcast::<gtk::Widget>();
    for status in [
        Status::Reading,
        Status::Disconnected,
        Status::Receiver,
        Status::Bluetooth,
        Status::NoPermission,
        Status::Unrecognized(Mismatch::Descriptor),
        Status::Failed(Error::Ambiguous(2)),
    ] {
        content.show(&status);
        assert_eq!(content.toasts.child(), Some(page.clone()), "{status:?}");
        // A leitura dura pouco e aparece só na linha do teclado.
        let reading = status == Status::Reading;
        assert_eq!(content.connection.is_revealed(), !reading, "{status:?}");
        assert_eq!(content.connection.title().is_empty(), reading);
        assert_eq!(content.controls.keyboard_subtitle().ends_with('…'), reading);
        assert!(content.controls.imp().apply.is_visible());
        assert_eq!(
            content.controls.imp().reset_group.is_visible(),
            matches!(status, Status::Failed(_)),
            "{status:?}"
        );
    }
    let action = |status| {
        content.show(&status);
        content
            .connection
            .action_name()
            .map(|name| name.to_string())
    };
    assert_eq!(
        action(Status::NoPermission).as_deref(),
        Some("win.permission-help")
    );
    assert_eq!(
        action(Status::Failed(Error::Ambiguous(2))).as_deref(),
        Some("win.retry")
    );
    assert_eq!(
        action(Status::Unrecognized(Mismatch::Descriptor)).as_deref(),
        Some("win.keyboard")
    );
    assert_eq!(action(Status::Bluetooth), None);

    // Ajustes feitos sem o teclado esperam o cabo para serem aplicados.
    content.show(&Status::Disconnected);
    content.controls.offer(Change {
        brightness: Some(3),
        ..Change::default()
    });
    assert!(content.controls.has_edits());
    assert!(!content.controls.apply_action().is_enabled());
    content.controls.apply_action().activate(None);
    assert_eq!(sent.get(), 0, "nada é enviado sem o cabo");
    content.show(&Status::Ready(lighting));
    assert!(!content.connection.is_revealed());
    assert!(!content.offer.is_revealed(), "não são da última escolha");
    assert!(content.controls.has_edits() && content.controls.apply_action().is_enabled());
    assert_eq!(content.preferences.last_lighting(), Some(lighting));

    // Abrir de novo mostra o último estado lido, sem o teclado.
    let (content, _) = open(preferences);
    content.show(&Status::Disconnected);
    assert!(!content.controls.has_edits());
    assert_eq!(content.controls.preview_lighting(), Some(lighting));
}

fn untested() -> Status {
    Status::Revision(Some(Revision {
        usb: Some("1200".into()),
        ..Revision::default()
    }))
}

fn check_untested() {
    let blue = Rgb::new(0x35, 0x84, 0xe4);
    let red = Rgb::new(0xff, 0, 0);
    let lighting = |mode| Lighting {
        mode,
        color: Some(red),
        brightness: 9,
        custom_slot: red,
        effects: Default::default(),
    };
    // A última escolha com um efeito não é oferecida, e a reação ligada não
    // segura a cor do sistema.
    let (preferences, _) = crate::settings::tests::in_memory();
    preferences.save_choice(&Change {
        power: Some(true),
        style: Effect::new(6).map(Style::Effect),
        ..Change::default()
    });
    preferences.set_activation(gf75_core::Activation::Always);
    preferences.set_sync(true);
    let sent = Rc::new(RefCell::new(Vec::new()));
    let record = sent.clone();
    let content = Content::new(preferences, move |change: Change| {
        record.borrow_mut().push(change);
    });
    content.show(&untested());
    content.show(&Status::Reading);
    content.show(&Status::Ready(lighting(Mode::Fixed)));
    assert!(!content.controls.has_edits() && !content.offer.is_revealed());
    assert!(!content.reaction.is_supported());
    assert!(content.connection.is_revealed());
    assert_eq!(
        content.connection.action_name().as_deref(),
        Some("win.keyboard")
    );
    assert!(content.controls.preview_lighting().is_some());
    content.set_accent(Accent::Available(red));
    content.set_accent(Accent::Available(blue));
    wait(SYNC_DELAY * 2);
    assert_eq!(
        sent.take(),
        [Change {
            style: Some(Style::Fixed),
            color: Some(blue),
            ..Change::default()
        }]
    );

    // Sem o cabo, a prévia volta a mostrar tudo.
    content.show(&Status::Disconnected);
    assert!(content.reaction.is_supported());
    assert!(content.revision.borrow().is_none());

    // Na revisão testada, não há aviso.
    content.show(&Status::Revision(Some(Revision {
        known: true,
        features: Features {
            effects: true,
            direct: true,
        },
        ..Revision::default()
    })));
    content.show(&Status::Ready(lighting(Mode::Fixed)));
    assert!(!content.connection.is_revealed());
}

fn check_details() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let content = Content::new(preferences, |_| {});
    let window = adw::Window::builder().content(&content.view()).build();
    let refreshed = Rc::new(Cell::new(0));
    let count = refreshed.clone();
    let action = gio::SimpleAction::new("refresh", None);
    action.connect_activate(move |_, _| count.set(count.get() + 1));
    let actions = gio::SimpleActionGroup::new();
    actions.add_action(&action);
    window.insert_action_group("win", Some(&actions));
    window.present();
    let states = |system| {
        Status::States(States {
            system: Some(system),
            ..States::default()
        })
    };
    let live = Frame::off(&gf75_core::Layout::f75(), gf75_core::Accuracy::Exact);
    content.show(&states(gf75_core::System::Mac));
    content.show(&Status::Ready(Lighting::fallback()));

    // Aberta com a reação nos LEDs, não oferece atualizar.
    content.show_live(Some(live));
    content.open_details(&window);
    wait(Duration::from_millis(300));
    let check = |check: &dyn Fn(&DetailsDialog)| check(content.details.borrow().as_ref().unwrap());
    check(&|details| {
        assert!(!details.refresh_button().is_sensitive());
        assert_eq!(details.system_row().subtitle().as_deref(), Some("Mac"));
    });
    content.show_live(None);
    check(&|details| {
        assert!(details.refresh_button().is_sensitive());
        details.refresh_button().emit_clicked();
    });
    assert_eq!(refreshed.get(), 1);

    // Acompanha uma troca, e some sem o cabo.
    content.show(&states(gf75_core::System::Android));
    content.show(&Status::Ready(Lighting::fallback()));
    check(&|details| assert_eq!(details.system_row().subtitle().as_deref(), Some("Android")));
    content.show(&Status::Disconnected);
    check(&|details| assert!(!details.system_row().is_visible()));

    // Uma falha ao aplicar continua disponível para copiar depois da releitura.
    content.show(&Status::ApplyFailed(Error::Hid("sem resposta".into())));
    content.show(&Status::Ready(Lighting::fallback()));
    check(&|details| assert!(details.copied().contains("sem resposta")));
    window.close();
}

/// Tudo o que é interativo é alcançado com Tab; a prévia, que só mostra, não.
fn check_focus() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let content = Content::new(preferences, |_| {});
    content.set_accent(Accent::Available(Rgb::new(0x35, 0x84, 0xe4)));
    content.show(&Status::NoPermission);
    content.controls.offer(Change {
        brightness: Some(3),
        ..Change::default()
    });
    let window = adw::Window::builder()
        .default_width(480)
        .default_height(700)
        .width_request(MIN_SIZE.0)
        .height_request(MIN_SIZE.1)
        .content(&content.view())
        .build();
    // A janela real tem a ação; sem ela, o botão do aviso fica desativado.
    let actions = gio::SimpleActionGroup::new();
    actions.add_action(&gio::SimpleAction::new("permission-help", None));
    actions.add_action(content.controls.apply_action());
    actions.add_action(content.controls.discard_action());
    window.insert_action_group("win", Some(&actions));
    // Os mesmos da janela real, que dependem do tamanho mínimo dela.
    for breakpoint in content.breakpoints() {
        window.add_breakpoint(breakpoint);
    }
    window.present();
    // Ao aplicar um breakpoint, a libadwaita oculta o conteúdo até o quadro
    // seguinte, e o foco se perde.
    wait_until("a janela se adaptar à largura", || {
        content.switcher_bar.reveals() && content.controls.is_mapped()
    });
    // Em uma janela inativa, as listas não passam o foco adiante.
    wait_until("a janela ficar ativa", || window.is_active());

    let mut reached: Vec<gtk::Widget> = Vec::new();
    for _ in 0..200 {
        window.child_focus(gtk::DirectionType::TabForward);
        // Como entre duas teclas: sem isso, o foco não avança.
        wait(Duration::from_millis(20));
        let Some(focus) = gtk::prelude::GtkWindowExt::focus(&window) else {
            continue;
        };
        if reached.len() > 1 && reached.first() == Some(&focus) {
            break;
        }
        if !reached.contains(&focus) {
            reached.push(focus);
        }
    }
    let inside = |widget: &gtk::Widget| {
        reached
            .iter()
            .any(|focus| focus == widget || focus.is_ancestor(widget))
    };
    let controls = &content.controls;
    assert!(inside(controls.imp().discard.upcast_ref()), "Descartar");
    assert!(
        !inside(controls.imp().apply.upcast_ref()),
        "Aplicar desativado fica fora"
    );
    assert!(inside(content.connection.upcast_ref()), "botão do aviso");
    // Liga/desliga, efeito, cor do sistema, 10 cores, outra cor e brilho.
    let in_page = reached
        .iter()
        .filter(|focus| focus.is_ancestor(controls))
        .count();
    assert!(in_page >= 15, "só {in_page} controles alcançados");
    // Uma parada por controle: a linha que o contém não recebe foco.
    for focus in &reached {
        assert!(
            !reached.iter().any(|other| other.is_ancestor(focus)),
            "{focus:?} fica dentro de outra parada"
        );
    }
    assert!(
        reached
            .iter()
            .all(|focus| focus.type_() != crate::keyboard_preview::KeyboardPreview::static_type()),
        "a prévia não recebe foco"
    );
    window.close();
}

/// Aplicar e descartar devolvem o foco ao controle de antes, mesmo que tenham
/// sido acionados pelos botões, que somem ou ficam desativados.
fn check_focus_return() {
    let blue = Rgb::new(0x35, 0x84, 0xe4);
    let ready = |brightness| {
        Status::Ready(Lighting {
            mode: Mode::Fixed,
            color: Some(blue),
            brightness,
            custom_slot: blue,
            effects: Default::default(),
        })
    };
    let (preferences, _) = crate::settings::tests::in_memory();
    let content = Content::new(preferences, |_| {});
    let controls = &content.controls;
    let window = adw::Window::builder()
        .default_width(700)
        .default_height(700)
        .content(&content.view())
        .build();
    let actions = gio::SimpleActionGroup::new();
    actions.add_action(controls.apply_action());
    actions.add_action(controls.discard_action());
    window.insert_action_group("win", Some(&actions));
    content.show(&ready(9));
    window.present();
    wait_until("a página aparecer", || controls.is_mapped());
    wait(Duration::from_millis(200));

    let focus = || gtk::prelude::GtkWindowExt::focus(&window);
    let edit = || {
        controls.offer(Change {
            brightness: Some(3),
            ..Change::default()
        });
        wait(Duration::from_millis(100));
        assert!(controls.imp().apply.is_sensitive() && controls.imp().discard.is_sensitive());
    };
    assert!(controls.child_focus(gtk::DirectionType::TabForward));
    controls.child_focus(gtk::DirectionType::TabForward);
    let before = focus().expect("um controle em foco");
    assert!(before.is_ancestor(controls));

    // Pelo atalho, com o foco no controle, e pelo botão. A gravação pode dar
    // certo, falhar ou ser interrompida pela desconexão.
    for by_button in [false, true] {
        for end in [ready(3), ready(9), Status::Disconnected] {
            let case = format!("{end:?}, botão: {by_button}");
            content.show(&ready(9));
            edit();
            if by_button {
                assert!(controls.imp().apply.grab_focus());
                controls.imp().apply.emit_clicked();
            } else {
                controls.apply_action().activate(None);
            }
            wait(Duration::from_millis(100));
            assert!(!controls.imp().apply.is_sensitive() && !controls.imp().discard.is_sensitive());
            content.show(&end);
            wait(Duration::from_millis(200));
            assert_eq!(focus().as_ref(), Some(&before), "aplicar: {case}");
        }
        content.show(&ready(9));
        edit();
        if by_button {
            assert!(controls.imp().discard.grab_focus());
            controls.imp().discard.emit_clicked();
        } else {
            controls.discard_action().activate(None);
        }
        wait(Duration::from_millis(200));
        assert!(!controls.has_edits());
        assert_eq!(focus().as_ref(), Some(&before), "descartar: {by_button}");
    }

    // Quem foi para outro lugar durante a gravação continua lá.
    edit();
    controls.apply_action().activate(None);
    assert!(content.menu_button.grab_focus());
    let moved = focus();
    content.show(&ready(3));
    wait(Duration::from_millis(200));
    assert_eq!(focus(), moved);
    assert_ne!(moved.as_ref(), Some(&before));
    window.close();
}

/// No menor tamanho, com texto normal e a 150%, nada passa da janela, e
/// Descartar e Aplicar aparecem em um lugar só.
fn check_sizes() {
    let settings = gtk::Settings::default().unwrap();
    let normal = settings.gtk_xft_dpi();
    for (scale, below) in [(100, false), (150, true)] {
        settings.set_gtk_xft_dpi(normal * scale / 100);
        for page in ["lighting", "reaction"] {
            let case = format!("{page} a {scale}%");
            let (preferences, _) = crate::settings::tests::in_memory();
            preferences.set_activation(gf75_core::Activation::Media);
            preferences.set_source_kind(crate::settings::SourceKind::Gradient);
            let content = Content::new(preferences, |_| {});
            content.show(&Status::NoPermission);
            content.stack.set_visible_child_name(page);
            let view = content.view();
            let window = adw::Window::builder()
                .default_width(MIN_SIZE.0)
                .default_height(MIN_SIZE.1)
                .width_request(MIN_SIZE.0)
                .height_request(MIN_SIZE.1)
                .content(&view)
                .build();
            for breakpoint in content.breakpoints() {
                window.add_breakpoint(breakpoint);
            }
            window.present();
            wait_until("a janela se adaptar à largura", || {
                content.switcher_bar.reveals() && content.stack.is_mapped()
            });
            assert_eq!((window.width(), window.height()), MIN_SIZE, "{case}");

            // Sem ajustes, a barra de baixo não ocupa espaço.
            let bar = content.bottom_actions.first_child().unwrap();
            let bar = bar.downcast::<gtk::ActionBar>().unwrap();
            assert!(!bar.is_revealed(), "{case}");
            content.controls.offer(Change {
                style: Effect::new(6).map(Style::Effect),
                brightness: Some(3),
                ..Change::default()
            });
            wait(Duration::from_millis(400));
            assert_eq!(bar.is_mapped() && bar.is_revealed(), below, "{case}");
            assert_eq!(content.controls.imp().apply.is_mapped(), !below, "{case}");
            assert_eq!(content.controls.imp().discard.is_mapped(), !below, "{case}");

            let (width, ..) = view.measure(gtk::Orientation::Horizontal, -1);
            let (height, ..) = view.measure(gtk::Orientation::Vertical, MIN_SIZE.0);
            assert!(width <= MIN_SIZE.0, "{case}: {width} px de largura");
            assert!(height <= MIN_SIZE.1, "{case}: {height} px de altura");
            window.close();
        }
    }
    settings.set_gtk_xft_dpi(normal);
}

/// Qualquer que seja o ambiente desta sessão, a situação dele chega logo.
fn check_portal() {
    let (sender, accents) = std::sync::mpsc::channel();
    let _watcher = AccentWatcher::start(move |accent| {
        let _ = sender.send(accent);
    });
    let accent = accents.recv_timeout(Duration::from_secs(5)).unwrap();
    eprintln!("cor de destaque: {accent:?}");
    assert_ne!(accent, Accent::Checking);
}

fn check_sync() {
    let blue = Rgb::new(0x35, 0x84, 0xe4);
    let orange = Rgb::new(0xed, 0x5b, 0x00);
    let green = Rgb::new(0x3a, 0x94, 0x4a);
    let ready = |color| {
        Status::Ready(Lighting {
            mode: Mode::Fixed,
            color: Some(color),
            brightness: 9,
            custom_slot: color,
            effects: Default::default(),
        })
    };
    let open = |synced| {
        let (preferences, _) = crate::settings::tests::in_memory();
        preferences.set_sync(synced);
        let applied = Rc::new(RefCell::new(Vec::new()));
        let record = applied.clone();
        let content = Content::new(preferences, move |change: Change| {
            record.borrow_mut().push(change.color.unwrap());
        });
        (content, applied)
    };

    // Ao abrir, a cor só é oferecida. Trocas seguidas geram um só envio.
    let (content, applied) = open(true);
    content.show(&ready(blue));
    content.set_accent(Accent::Available(orange));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), []);
    assert!(content.controls.has_edits());
    for color in [blue, orange, green] {
        content.set_accent(Accent::Available(color));
        // Uma releitura no meio não antecipa o envio.
        content.show(&ready(blue));
    }
    assert_eq!(applied.take(), []);
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), [green]);

    // Se falhar, não insiste sozinho.
    content.show(&Status::ApplyFailed(Error::Hid("falha".into())));
    content.show(&ready(blue));
    content.show(&ready(blue));
    assert_eq!(applied.take(), []);

    // Reconectar aplica uma vez, e só se a cor for outra.
    content.show(&Status::Disconnected);
    content.show(&Status::Reading);
    content.show(&ready(blue));
    content.show(&ready(blue));
    assert_eq!(applied.take(), [green]);
    content.show(&Status::Bluetooth);
    content.show(&ready(green));
    assert_eq!(applied.take(), []);

    // Uma troca com o teclado desconectado vale ao reconectar.
    content.show(&Status::Disconnected);
    content.set_accent(Accent::Available(orange));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), []);
    content.show(&ready(green));
    assert_eq!(applied.take(), [orange]);

    // Conectar antes de o portal responder também funciona.
    let (content, applied) = open(true);
    content.show(&Status::Disconnected);
    content.show(&ready(blue));
    assert_eq!(applied.take(), []);
    content.set_accent(Accent::Available(green));
    assert_eq!(applied.take(), [green]);

    // Iniciado sem janela, aplica já na primeira leitura.
    let (content, applied) = open(true);
    content.sync_due.set(true);
    content.show(&Status::Reading);
    content.set_accent(Accent::Available(green));
    content.show(&ready(blue));
    assert_eq!(applied.take(), [green]);

    // Com a opção desligada, nada é enviado.
    let (content, applied) = open(false);
    content.sync_due.set(true);
    content.show(&ready(blue));
    for color in [green, orange] {
        content.set_accent(Accent::Available(color));
    }
    wait(SYNC_DELAY * 2);
    content.show(&Status::Disconnected);
    content.show(&ready(blue));
    assert_eq!(applied.take(), []);
    assert!(!content.controls.has_edits());

    // A cor do sistema vai sozinha, sem levar os ajustes pendentes.
    let (preferences, _) = crate::settings::tests::in_memory();
    preferences.set_sync(true);
    let sent = Rc::new(RefCell::new(Vec::new()));
    let record = sent.clone();
    let content = Content::new(preferences, move |change: Change| {
        record.borrow_mut().push(change);
    });
    content.show(&ready(blue));
    content.set_accent(Accent::Available(blue));
    content.controls.offer(Change {
        brightness: Some(2),
        ..Change::default()
    });
    content.set_accent(Accent::Available(green));
    wait(SYNC_DELAY * 2);
    assert_eq!(
        sent.take(),
        [Change {
            style: Some(Style::Fixed),
            color: Some(green),
            ..Change::default()
        }]
    );
    content.show(&ready(green));
    assert!(content.controls.has_edits(), "o ajuste continua pendente");
}

fn check_loss() {
    let blue = Rgb::new(0x35, 0x84, 0xe4);
    let green = Rgb::new(0x3a, 0x94, 0x4a);
    let ready = |color| {
        Status::Ready(Lighting {
            mode: Mode::Fixed,
            color: Some(color),
            brightness: 9,
            custom_slot: color,
            effects: Default::default(),
        })
    };
    let open = |synced| {
        let (preferences, _) = crate::settings::tests::in_memory();
        preferences.set_sync(synced);
        let applied = Rc::new(RefCell::new(Vec::new()));
        let record = applied.clone();
        let content = Content::new(preferences, move |change: Change| {
            record.borrow_mut().push(change.color);
        });
        let window = adw::Window::builder().content(&content.view()).build();
        content.show(&ready(blue));
        (content, applied, window)
    };
    let warned = |content: &Content| content.loss.borrow().is_some();

    // Nada é gravado quando a cor some, e o aviso aparece uma vez.
    let (content, applied, window) = open(true);
    window.present();
    wait(Duration::from_millis(200));
    content.set_accent(Accent::Unsupported);
    assert!(!warned(&content), "sem cor desde o início não é perda");
    content.set_accent(Accent::Available(blue));
    content.set_accent(Accent::Unset);
    assert!(warned(&content));
    content.loss.take().unwrap().dismiss();
    content.set_accent(Accent::NoPortal);
    assert!(!warned(&content), "a mesma perda só é avisada uma vez");
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), []);
    assert!(content.preferences.sync() && !content.controls.has_edits());

    // De volta, a sincronização continua, e o aviso que restar sai da tela.
    content.set_accent(Accent::Available(green));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), [Some(green)]);
    content.show(&ready(green));
    content.set_accent(Accent::Unset);
    assert!(warned(&content));
    content.set_accent(Accent::Available(green));
    assert!(!warned(&content));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), [], "a mesma cor não é gravada de novo");

    // Uma troca que some antes do envio não é gravada.
    content.set_accent(Accent::Available(blue));
    content.set_accent(Accent::Unset);
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), []);
    window.close();

    // Com a janela fechada, o aviso espera a próxima abertura.
    let (content, _, window) = open(true);
    content.set_accent(Accent::Available(blue));
    content.set_accent(Accent::Unset);
    assert!(!warned(&content));
    window.present();
    wait(Duration::from_millis(200));
    assert!(warned(&content));
    window.close();

    // Se a cor voltar antes disso, não há o que avisar.
    let (content, _, window) = open(true);
    content.set_accent(Accent::Available(blue));
    content.set_accent(Accent::Unset);
    content.set_accent(Accent::Available(blue));
    window.present();
    wait(Duration::from_millis(200));
    assert!(!warned(&content));
    window.close();

    // Sem seguir o sistema, não avisa. A reação que o segue avisa também.
    let (content, applied, window) = open(false);
    window.present();
    wait(Duration::from_millis(200));
    content.set_accent(Accent::Available(green));
    content.set_accent(Accent::Unset);
    assert!(!warned(&content));
    content
        .preferences
        .set_activation(gf75_core::Activation::Always);
    content.set_accent(Accent::Available(green));
    content.set_accent(Accent::Unset);
    assert!(warned(&content));

    // Com a reação ligada, a retomada espera ela ser desligada.
    let (content, applied_on, other) = open(true);
    content
        .preferences
        .set_activation(gf75_core::Activation::Always);
    content.set_accent(Accent::Available(blue));
    content.set_accent(Accent::Unset);
    content.set_accent(Accent::Available(green));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied_on.take(), []);
    content
        .preferences
        .set_activation(gf75_core::Activation::Off);
    content.sync_if_due();
    assert_eq!(applied_on.take(), [Some(green)]);
    assert_eq!(applied.take(), []);
    window.close();
    other.close();
}

/// Versão nova: aviso, marca no menu, novidades e "Ignorar esta versão".
fn check_updates() {
    use crate::update::tests::{RESPONSE, offline};
    let action = |content: &Content| {
        content
            .app_items
            .item_attribute_value(UPDATE_ITEM, gio::MENU_ATTRIBUTE_ACTION, None)
            .and_then(|action| action.get::<String>())
    };
    let open = |body: &str| {
        let (preferences, _) = crate::settings::tests::in_memory();
        let content = Content::new(preferences.clone(), |_| {});
        content.set_updater(Rc::new(offline(preferences, body)));
        let window = adw::Window::builder().content(&content.view()).build();
        window.present();
        (content, window)
    };

    // Nada novo: só a opção no menu.
    let (content, window) = open("[]");
    assert!(!content.update.is_revealed());
    assert_eq!(action(&content).as_deref(), Some("win.check-updates"));
    assert!(!content.open_news());
    // Uma falha só aparece para quem pediu a verificação.
    content.check_updates(false);
    content.check_updates(true);
    content.check_updates(true);
    assert!(content.asked.get());
    wait(Duration::from_millis(500));
    assert!(!content.asked.get());
    assert!(content.checking.borrow().is_none());
    assert!(!content.updater.get().unwrap().is_checking());
    window.close();

    // Versão nova: o aviso dá lugar aos do teclado, mas o menu fica marcado.
    let (content, window) = open(RESPONSE);
    let items = content.app_items.n_items();
    content.show(&Status::Disconnected);
    assert!(!content.update.is_revealed());
    assert!(content.menu_button.has_css_class("accent"));
    assert_eq!(action(&content).as_deref(), Some("win.news"));
    content.connection.set_revealed(false);
    assert!(content.update.is_revealed());
    assert!(content.update.title().contains("1.3.0"));
    assert!(content.open_news());

    // Ignorada: tudo volta ao normal, mas a lista ainda pode ser aberta.
    content
        .updater
        .get()
        .unwrap()
        .ignore(&gf75_core::Version::new(1, 3, 0));
    assert!(!content.update.is_revealed());
    assert!(!content.menu_button.has_css_class("accent"));
    assert_eq!(action(&content).as_deref(), Some("win.check-updates"));
    assert_eq!(content.app_items.n_items(), items);
    assert!(content.open_news());
    window.close();
}

fn check_background() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let app = adw::Application::builder()
        .application_id(crate::APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let window = adw::ApplicationWindow::builder().application(&app).build();
    let writing = Rc::new(Cell::new(false));
    let busy = writing.clone();
    keep_in_background(&window, preferences.clone(), move |_| busy.get());
    window.present();
    wait(Duration::from_millis(200));

    // Ligada: fechar esconde, e o app reencontra a mesma janela.
    preferences.set_background(true);
    window.close();
    wait(Duration::from_millis(200));
    assert!(!window.is_visible());
    assert_eq!(app.active_window().as_ref(), Some(window.upcast_ref()));
    window.present();
    assert!(window.is_visible());

    // Desligada, mas gravando: a janela continua aberta.
    preferences.set_background(false);
    writing.set(true);
    window.close();
    wait(Duration::from_millis(200));
    assert!(window.is_visible());
    writing.set(false);

    // Desligada: fechar remove a única janela, o que encerra o app.
    window.close();
    wait(Duration::from_millis(200));
    assert!(app.windows().is_empty());
}

/// "Encerrar" acompanha a opção de segundo plano, no fim do menu.
fn check_menu() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let content = Content::new(preferences.clone(), |_| {});
    let window = adw::Window::builder().content(&content.view()).build();
    let actions = || {
        let menu = content.menu_button.menu_model().unwrap();
        let groups = (0..menu.n_items()).map(|group| {
            let items = menu
                .item_link(group, gio::MENU_LINK_SECTION)
                .expect("todo item fica em um grupo");
            (0..items.n_items())
                .map(|item| {
                    items
                        .item_attribute_value(item, gio::MENU_ATTRIBUTE_ACTION, None)
                        .and_then(|action| action.get::<String>())
                        .unwrap()
                })
                .collect::<Vec<_>>()
        });
        groups.collect::<Vec<_>>()
    };
    let standard = ["win.preferences", "win.shortcuts", "win.about"];
    preferences.set_background(false);
    let shown = actions();
    assert_eq!(shown[0], ["win.keyboard"]);
    assert_eq!(shown[1], standard);
    assert!(shown[2].is_empty());
    preferences.set_background(true);
    assert_eq!(actions()[1], standard);
    assert_eq!(actions()[2], ["app.quit"]);
    preferences.set_background(false);
    assert!(actions()[2].is_empty());
    window.close();
}

/// O sistema encerra um app em segundo plano pela ação `quit`, com a janela
/// escondida. A pergunta e o aviso precisam aparecer.
fn check_quit() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let app = adw::Application::builder()
        // Diferente do de `check_background`, no mesmo processo.
        .application_id("br.dev.vinicgobbi.gf75.teste")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    add_quit(&app);
    let content = Content::new(preferences, |_| {});
    content.show(&Status::Ready(Lighting::fallback()));
    let window = adw::ApplicationWindow::builder()
        .application(&app)
        .content(&content.view())
        .build();
    CONTENT.with(|slot| assert!(slot.set(content.clone()).is_ok()));

    // Gravando: o aviso mostra a janela, que nunca tinha aparecido.
    assert!(!window.is_visible());
    content.warn_writing();
    assert!(window.is_visible());

    content.controls.offer(Change {
        brightness: Some(3),
        ..Change::default()
    });
    assert!(content.controls.has_edits());
    // `run` só termina quando o app encerra.
    let finished = Rc::new(Cell::new(false));
    let (record, target, hidden) = (finished.clone(), app.clone(), window.clone());
    glib::spawn_future_local(async move {
        for response in ["cancel", "discard"] {
            hidden.set_visible(false);
            target.activate_action("quit", None);
            assert!(hidden.is_visible(), "a janela aparece antes da pergunta");
            glib::timeout_future(Duration::from_millis(300)).await;
            let dialog = hidden
                .visible_dialog()
                .and_downcast::<adw::AlertDialog>()
                .expect("a pergunta");
            record.set(response == "discard");
            dialog.emit_by_name::<()>("response", &[&response]);
            dialog.force_close();
            glib::timeout_future(Duration::from_millis(300)).await;
        }
    });
    let _hold = app.hold();
    app.connect_activate(|_| {});
    app.run_with_args::<&str>(&[]);
    assert!(finished.get(), "só encerra depois de confirmar o descarte");
    window.destroy();
}

fn wait(time: Duration) {
    let context = glib::MainContext::default();
    let start = Instant::now();
    while start.elapsed() < time {
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Espera uma situação que depende de quadros desenhados, sem contar com um
/// tempo fixo, que varia com o ambiente.
fn wait_until(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "tempo esgotado: {what}"
        );
        wait(Duration::from_millis(20));
    }
}

/// Confere os widgets de todas as telas. Roda na CI, em um servidor gráfico
/// próprio, com `make check-ui`.
///
/// O GTK só aceita uma thread, então tudo fica no mesmo teste.
#[test]
#[ignore = "precisa de um servidor gráfico: make check-ui"]
fn verifica_a_interface() {
    adw::init().unwrap();
    crate::resources::register();
    // O Broadway do GTK 4.14 não informa o DPI do texto, e os breakpoints em
    // `sp` nunca se aplicam. Fixo, o resultado é igual em qualquer ambiente.
    gtk::Settings::default()
        .expect("servidor gráfico")
        .set_gtk_xft_dpi(96 * 1024);
    // Primeiro, porque precisa da janela ativa, que o ambiente pode negar às
    // que o mesmo processo abre depois.
    check_focus();
    check_focus_return();
    check_sizes();
    crate::lighting_page::tests::check_controls();
    crate::keyboard_preview::tests::check_preview();
    crate::reaction_page::tests::check_reaction();
    check_last_choice();
    check_offline();
    check_untested();
    check_details();
    check_portal();
    check_sync();
    check_loss();
    check_background();
    check_updates();
    check_menu();
    check_quit();
    let window = adw::Window::new();
    window.present();
    crate::shortcuts_dialog::tests::check_shortcuts(&window, || {
        wait(Duration::from_millis(300));
    });
    window.close();
    crate::about_dialog::tests::check_about();
    crate::preferences_dialog::tests::check_dialog(|| wait(Duration::from_millis(100)));
}

/// Gera uma imagem de cada estado, para conferência visual:
///
/// `GF75_CAPTURAS=/tmp/telas cargo test -p gf75-gtk captura_as_telas -- --ignored`
#[test]
#[ignore = "precisa de uma sessão gráfica"]
fn captura_as_telas() {
    let dir = std::env::var("GF75_CAPTURAS").expect("defina GF75_CAPTURAS");
    let dir = std::path::Path::new(&dir);
    adw::init().unwrap();
    crate::resources::register();

    let lighting = Lighting {
        mode: Mode::Fixed,
        color: Some(Rgb::new(0x35, 0x84, 0xe4)),
        brightness: 9,
        custom_slot: Rgb::new(0xff, 0, 0),
        effects: [Settings {
            color: None,
            brightness: 9,
            speed: 3,
        }; 17],
    };
    let effect = |number| {
        Status::Ready(Lighting {
            mode: Mode::Effect(Effect::new(number).unwrap()),
            ..lighting
        })
    };
    let screens = [
        ("sem-teclado", Status::Disconnected),
        ("receptor", Status::Receiver),
        ("bluetooth", Status::Bluetooth),
        ("lendo", Status::Reading),
        ("sem-permissao", Status::NoPermission),
        (
            "falha",
            Status::Failed(Error::Hid("resposta <inválida> & curta".into())),
        ),
        (
            "falha-ao-aplicar",
            Status::ApplyFailed(Error::Hid("resposta <inválida> & curta".into())),
        ),
        (
            "estreita-falha-ao-aplicar",
            Status::ApplyFailed(Error::Hid("resposta <inválida> & curta".into())),
        ),
        (
            "detalhes-falha",
            Status::Failed(Error::Hid("resposta <inválida> & curta".into())),
        ),
        (
            "nao-reconhecido",
            Status::Unrecognized(Mismatch::Descriptor),
        ),
        ("nao-testada", Status::Ready(lighting)),
        ("nao-testada-reacao", Status::Ready(lighting)),
        ("detalhes", Status::Ready(lighting)),
        ("detalhes-nao-testada", Status::Ready(lighting)),
        (
            "detalhes-nao-reconhecido",
            Status::Unrecognized(Mismatch::Product(Some("Outro <teclado>".into()))),
        ),
        ("cabo", Status::Ready(lighting)),
        ("cor-do-sistema-perdida", Status::Ready(lighting)),
        ("sem-cor-do-sistema", Status::Ready(lighting)),
        ("reacao-sem-cor-do-sistema", Status::Ready(lighting)),
        (
            "principal",
            Status::Ready(Lighting {
                mode: Mode::Effect(Effect::new(6).unwrap()),
                effects: [Settings {
                    color: Some(Rgb::new(0, 0xff, 0xff)),
                    brightness: 9,
                    speed: 2,
                }; 17],
                ..lighting
            }),
        ),
        ("ultima-escolha", Status::Ready(lighting)),
        ("preferencias", Status::Ready(lighting)),
        ("sobre", Status::Ready(lighting)),
        ("atualizacao", Status::Ready(lighting)),
        ("novidades", Status::Ready(lighting)),
        ("atalhos", Status::Ready(lighting)),
        ("estreita", Status::Ready(lighting)),
        (
            "predefinida",
            Status::Ready(Lighting {
                color: Some(Rgb::new(0xff, 0xff, 0x00)),
                ..lighting
            }),
        ),
        (
            "modo-desconhecido",
            Status::Ready(Lighting {
                mode: Mode::Other,
                ..lighting
            }),
        ),
        ("efeito", effect(6)),
        ("efeito-reativo", effect(4)),
        ("efeito-cores-proprias", effect(15)),
        ("estreita-pendente", Status::Ready(lighting)),
        ("pendente", Status::Ready(lighting)),
        ("estreita-alta", effect(6)),
        ("estreita-ampliada", Status::NoPermission),
        ("estreita-ampliada-detalhes", Status::Ready(lighting)),
        ("larga", effect(6)),
        (
            "claro",
            Status::Ready(Lighting {
                mode: Mode::Effect(Effect::new(6).unwrap()),
                effects: [Settings {
                    color: Some(Rgb::new(0, 0xff, 0xff)),
                    brightness: 9,
                    speed: 2,
                }; 17],
                ..lighting
            }),
        ),
        ("reacao", Status::Ready(lighting)),
        ("reacao-ativa", Status::Ready(lighting)),
        ("reacao-cores", Status::Ready(lighting)),
        ("tema-claro", Status::Ready(lighting)),
        ("tema-claro-arco-iris", effect(15)),
    ];
    for (name, status) in screens {
        let (preferences, _) = crate::settings::tests::in_memory();
        if ["ultima-escolha", "estreita-pendente"].contains(&name) {
            preferences.save_choice(&Change {
                color: Some(Rgb::new(0, 0, 0xff)),
                brightness: Some(5),
                ..Change::default()
            });
        }
        if ["sem-cor-do-sistema", "cor-do-sistema-perdida"].contains(&name) {
            preferences.set_sync(true);
        }
        if name.starts_with("reacao") {
            preferences.set_activation(if name == "reacao" {
                gf75_core::Activation::Media
            } else {
                gf75_core::Activation::Always
            });
            preferences.set_source_kind(crate::settings::SourceKind::Gradient);
            preferences.set_reaction_colors(&[
                Rgb::new(0xff, 0x00, 0x00),
                Rgb::new(0x80, 0x00, 0xff),
                Rgb::new(0x00, 0x00, 0xff),
            ]);
            if name == "reacao-ativa" {
                preferences.set_reaction_effect(gf75_core::ReactionEffect::Spectrum);
            }
            if name == "reacao-sem-cor-do-sistema" {
                preferences.set_source_kind(crate::settings::SourceKind::System);
            }
            if name == "reacao-cores" {
                preferences.set_source_kind(crate::settings::SourceKind::Multicolor);
            }
        }
        adw::StyleManager::default().set_color_scheme(
            if name.starts_with("tema-claro") || name == "claro" {
                adw::ColorScheme::ForceLight
            } else {
                adw::ColorScheme::Default
            },
        );
        // Texto a 150% só nestas telas.
        let settings = gtk::Settings::default().unwrap();
        settings.reset_property("gtk-xft-dpi");
        if name.contains("ampliada") {
            settings.set_gtk_xft_dpi(settings.gtk_xft_dpi() * 3 / 2);
        }
        let content = Content::new(preferences, |_| {});
        content.set_accent(match name {
            "modo-desconhecido" => Accent::NoPortal,
            "sem-cor-do-sistema" | "reacao-sem-cor-do-sistema" => Accent::Unsupported,
            _ => Accent::Available(Rgb::new(0x35, 0x84, 0xe4)),
        });
        if name.contains("nao-testada") {
            content.show(&untested());
        } else if name == "detalhes" {
            content.show(&Status::Revision(Some(Revision {
                usb: Some("1100".into()),
                known: true,
                features: Features {
                    effects: true,
                    direct: true,
                },
            })));
        }
        if name == "detalhes" {
            content.show(&Status::States(States {
                system: Some(gf75_core::System::Windows),
                win_locked: Some(false),
                knob: Some(gf75_core::KnobMode::Office),
            }));
        }
        content.show(&status);
        if name.starts_with("reacao") || name == "nao-testada-reacao" {
            content.stack.set_visible_child_name("reaction");
        }
        if name == "reacao-ativa" {
            let settings = content.preferences.reaction();
            let mut reaction = gf75_core::Reaction::new(
                &gf75_core::Layout::f75(),
                settings.source,
                Rgb::new(0x35, 0x84, 0xe4),
            );
            reaction.set_effect(settings.effect);
            // Graves fortes, caindo para os agudos, com um pico nos médios.
            let spectrum = std::array::from_fn(|band| {
                let band = band as f32;
                0.95 - 0.05 * band + 0.3 * (-(band - 7.0).powi(2) / 4.0).exp()
            });
            let levels = gf75_core::Levels {
                intensity: 0.7,
                pulse: 0.7,
                spectrum,
                ..gf75_core::Levels::default()
            };
            let frame = reaction.frame(&levels, std::time::Duration::ZERO);
            content.show_live(Some(frame.preview()));
        }
        if ["pendente", "estreita-ampliada"].contains(&name) {
            content.controls.offer(Change {
                color: Some(Rgb::new(0xff, 0x40, 0x80)),
                brightness: Some(6),
                ..Change::default()
            });
        }
        if ["atualizacao", "novidades"].contains(&name) {
            let updater = crate::update::tests::offline(
                content.preferences.clone(),
                crate::update::tests::RESPONSE,
            );
            content.set_updater(Rc::new(updater));
        }
        let window = adw::Window::builder()
            .title("GF75")
            .default_width(match name {
                "larga" => 1200,
                _ if name.starts_with("estreita") => 360,
                _ => 480,
            })
            .default_height(match name {
                "larga" => 800,
                "estreita-alta" => 900,
                "reacao-cores" | "reacao-sem-cor-do-sistema" => 1300,
                _ if name.starts_with("estreita-ampliada") => 640,
                _ if name.starts_with("estreita") => MIN_SIZE.1,
                _ => 700,
            })
            .content(&content.view())
            .build();
        for breakpoint in content.breakpoints() {
            window.add_breakpoint(breakpoint);
        }
        window.present();
        if name == "cor-do-sistema-perdida" {
            content.set_accent(Accent::Unset);
        }
        if name == "preferencias" {
            let (preferences, _) = crate::settings::tests::in_memory();
            PreferencesDialog::new(&preferences).present(Some(&window));
        }
        if name.starts_with("detalhes") || name.ends_with("detalhes") {
            content.open_details(&window);
        }
        if name == "novidades" {
            content.open_news();
        }
        if name == "sobre" {
            about_dialog().present(Some(&window));
        }
        if name == "atalhos" {
            show_shortcuts(&window);
        }

        // Tempo para as animações de abertura terminarem.
        wait(Duration::from_millis(1000));
        let (width, height) = (window.width(), window.height());
        let snapshot = gtk::Snapshot::new();
        gtk::WidgetPaintable::new(Some(&window)).snapshot(
            &snapshot,
            f64::from(width),
            f64::from(height),
        );
        let node = snapshot.to_node().expect("janela vazia");
        window
            .native()
            .and_then(|native| native.renderer())
            .expect("sem renderizador")
            .render_texture(node, None)
            .save_to_png(dir.join(format!("{name}.png")))
            .unwrap();
        window.close();
    }
}
