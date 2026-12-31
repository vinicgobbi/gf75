// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use gf75_core::{Effect, Lighting, Mismatch, Mode, Rgb, Settings, Style};

use super::*;

/// O mesmo do template.
const MIN_SIZE: (i32, i32) = (360, 294);

/// A janela de verdade, sem o teclado: `on_apply` recebe o que iria para ele.
fn open_window(preferences: Preferences, on_apply: impl Fn(Change) + 'static) -> Window {
    let window = Window::new(preferences);
    window.connect_apply(on_apply);
    window
}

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
        let window = open_window(preferences, move |change| record.set(Some(change)));
        (window, applied)
    };

    // Teclado igual à última escolha: nada a oferecer, nem depois.
    let (window, _) = open();
    window.receive(&ready(blue));
    assert!(!window.imp().offer_banner.is_revealed());
    window.receive(&ready(yellow));
    assert!(!window.imp().lighting_page.has_edits());

    // Diferente: fica pronta, mas só é enviada pelo clique.
    let (window, applied) = open();
    window.receive(&Status::Reading);
    window.receive(&ready(yellow));
    assert!(window.imp().offer_banner.is_revealed());
    assert_eq!(applied.get(), None);

    // Encerrar com ela pendente pergunta antes; só "Descartar" encerra.
    let quit = Rc::new(Cell::new(0));
    for (response, expected) in [("cancel", 0), ("discard", 1)] {
        let count = quit.clone();
        let dialog = window.confirm_discard(move || count.set(count.get() + 1));
        dialog.emit_by_name::<()>("response", &[&response]);
        assert_eq!(quit.get(), expected, "{response}");
    }

    window.imp().lighting_page.apply_action().activate(None);
    assert_eq!(applied.get(), Some(choice));
    // Só o sucesso é anunciado, e uma vez.
    window.receive(&Status::ApplyFailed(Error::Hid("falha".into())));
    window.receive(&ready(yellow));
    assert!(window.imp().announced.borrow().is_empty());
    window.imp().lighting_page.apply_action().activate(None);
    window.receive(&ready(blue));
    window.receive(&ready(blue));
    assert_eq!(window.imp().announced.borrow().len(), 1);
    assert!(!window.imp().offer_banner.is_revealed());

    // "Manter atual" descarta e esquece.
    let (window, applied) = open();
    window.receive(&ready(yellow));
    window
        .imp()
        .offer_banner
        .emit_by_name::<()>("button-clicked", &[]);
    assert!(!window.imp().lighting_page.has_edits());
    assert!(!window.imp().offer_banner.is_revealed());
    assert_eq!(window.preferences().choice(), Change::default());
    assert_eq!(applied.get(), None);

    // "Descartar" também volta ao teclado e esquece a última escolha.
    let (window, applied) = open();
    window.receive(&ready(yellow));
    window.imp().lighting_page.discard_action().activate(None);
    assert!(!window.imp().lighting_page.has_edits());
    assert!(!window.imp().offer_banner.is_revealed());
    assert_eq!(window.preferences().choice(), Change::default());
    assert_eq!(applied.get(), None);

    // Com a cor do sistema ligada, ela vale no lugar da última cor.
    let (preferences, _) = crate::settings::tests::in_memory();
    preferences.save_choice(&choice);
    preferences.set_sync(true);
    let window = open_window(preferences, |_| {});
    window.receive(&ready(yellow));
    assert!(window.imp().offer_banner.is_revealed());
    window.set_accent(Accent::Available(yellow));
    assert!(!window.imp().lighting_page.has_edits());
    assert!(!window.imp().offer_banner.is_revealed());
    assert!(window.preferences().sync());
}

/// O leitor de tela não percebe as faixas sozinho.
fn check_banner_announcements() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let window = open_window(preferences, |_| {});
    let announced = || window.imp().announced.take();
    let title = || window.imp().connection_banner.title().to_string();

    // Sem o foco na janela, o anúncio espera e vale o que ainda está na tela.
    window.receive(&Status::Disconnected);
    window.receive(&Status::NoPermission);
    assert!(announced().is_empty());
    window.announce_banners();
    assert_eq!(announced(), [title()]);
    window.announce_banners();
    assert!(announced().is_empty(), "não repete");

    // O mesmo estado não é anunciado de novo; outro, sim.
    window.receive(&Status::NoPermission);
    window.announce_banners();
    assert!(announced().is_empty());
    window.receive(&Status::Receiver);
    window.announce_banners();
    assert_eq!(announced(), [title()]);

    window.receive(&Status::Bluetooth);
    window.receive(&Status::Reading);
    window.announce_banners();
    assert!(announced().is_empty(), "a faixa já saiu da tela");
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
        let window = open_window(preferences, move |_| record.set(record.get() + 1));
        (window, sent)
    };

    // Sem o teclado, os controles e a prévia aparecem no lugar de uma página.
    let (preferences, _) = crate::settings::tests::in_memory();
    let (window, sent) = open(preferences.clone());
    let page = window.imp().stack.clone().upcast::<gtk::Widget>();
    for status in [
        Status::Reading,
        Status::Disconnected,
        Status::Receiver,
        Status::Bluetooth,
        Status::NoPermission,
        Status::NoDeviceAccess,
        Status::Unrecognized(Mismatch::Descriptor),
        Status::Failed(Error::Ambiguous(2)),
    ] {
        window.receive(&status);
        assert_eq!(
            window.imp().toasts.child(),
            Some(page.clone()),
            "{status:?}"
        );
        // A leitura dura pouco e aparece só na linha do teclado.
        let reading = status == Status::Reading;
        assert_eq!(
            window.imp().connection_banner.is_revealed(),
            !reading,
            "{status:?}"
        );
        assert_eq!(window.imp().connection_banner.title().is_empty(), reading);
        assert_eq!(
            window
                .imp()
                .lighting_page
                .keyboard_subtitle()
                .ends_with('…'),
            reading
        );
        assert!(window.imp().apply_button.get_visible());
        assert_eq!(
            window.imp().lighting_page.imp().reset_group.get_visible(),
            matches!(status, Status::Failed(_)),
            "{status:?}"
        );
    }
    let action = |status| {
        window.receive(&status);
        window
            .imp()
            .connection_banner
            .action_name()
            .map(|name| name.to_string())
    };
    assert_eq!(
        action(Status::NoPermission).as_deref(),
        Some("win.permission-help")
    );
    assert_eq!(
        action(Status::NoDeviceAccess).as_deref(),
        Some("win.device-help")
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
    window.receive(&Status::Disconnected);
    window.imp().lighting_page.offer(Change {
        brightness: Some(3),
        ..Change::default()
    });
    assert!(window.imp().lighting_page.has_edits());
    assert!(!window.imp().lighting_page.apply_action().is_enabled());
    window.imp().lighting_page.apply_action().activate(None);
    assert_eq!(sent.get(), 0, "nada é enviado sem o cabo");
    window.receive(&Status::Ready(lighting));
    assert!(!window.imp().connection_banner.is_revealed());
    assert!(
        !window.imp().offer_banner.is_revealed(),
        "não são da última escolha"
    );
    assert!(
        window.imp().lighting_page.has_edits()
            && window.imp().lighting_page.apply_action().is_enabled()
    );
    assert_eq!(window.preferences().last_lighting(), Some(lighting));

    // Abrir de novo mostra o último estado lido, sem o teclado.
    let (window, _) = open(preferences);
    window.receive(&Status::Disconnected);
    assert!(!window.imp().lighting_page.has_edits());
    assert_eq!(
        window.imp().lighting_page.preview_lighting(),
        Some(lighting)
    );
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
    let window = open_window(preferences, move |change: Change| {
        record.borrow_mut().push(change);
    });
    window.receive(&untested());
    window.receive(&Status::Reading);
    window.receive(&Status::Ready(lighting(Mode::Fixed)));
    assert!(!window.imp().lighting_page.has_edits() && !window.imp().offer_banner.is_revealed());
    assert!(!window.imp().reaction_page.is_supported());
    assert!(window.imp().connection_banner.is_revealed());
    assert_eq!(
        window.imp().connection_banner.action_name().as_deref(),
        Some("win.keyboard")
    );
    assert!(window.imp().lighting_page.preview_lighting().is_some());
    window.set_accent(Accent::Available(red));
    window.set_accent(Accent::Available(blue));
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
    window.receive(&Status::Disconnected);
    assert!(window.imp().reaction_page.is_supported());
    assert!(window.imp().revision.borrow().is_none());

    // Na revisão testada, não há aviso.
    window.receive(&Status::Revision(Some(Revision {
        known: true,
        features: Features {
            effects: true,
            direct: true,
        },
        ..Revision::default()
    })));
    window.receive(&Status::Ready(lighting(Mode::Fixed)));
    assert!(!window.imp().connection_banner.is_revealed());
}

fn check_details() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let window = open_window(preferences, |_| {});
    let refreshed = Rc::new(Cell::new(0));
    let count = refreshed.clone();
    let action = gio::SimpleAction::new("refresh", None);
    action.connect_activate(move |_, _| count.set(count.get() + 1));
    // No lugar da ação que leria o teclado.
    window.add_action(&action);
    window.present();
    let states = |system| {
        Status::States(States {
            system: Some(system),
            ..States::default()
        })
    };
    let live = Frame::off(&gf75_core::Layout::f75(), gf75_core::Accuracy::Exact);
    window.receive(&states(gf75_core::System::Mac));
    window.receive(&Status::Ready(Lighting::fallback()));

    // Aberta com a reação nos LEDs, não oferece atualizar.
    window.show_live(Some(live));
    window.open_details();
    wait(Duration::from_millis(300));
    let check =
        |check: &dyn Fn(&DetailsDialog)| check(window.imp().details.borrow().as_ref().unwrap());
    check(&|details| {
        assert!(!details.refresh_button().is_sensitive());
        assert_eq!(details.system_row().subtitle().as_deref(), Some("Mac"));
    });
    window.show_live(None);
    check(&|details| {
        assert!(details.refresh_button().is_sensitive());
        details.refresh_button().emit_clicked();
    });
    assert_eq!(refreshed.get(), 1);

    // Acompanha uma troca, e some sem o cabo.
    window.receive(&states(gf75_core::System::Android));
    window.receive(&Status::Ready(Lighting::fallback()));
    check(&|details| assert_eq!(details.system_row().subtitle().as_deref(), Some("Android")));
    window.receive(&Status::Disconnected);
    check(&|details| assert!(!details.system_row().is_visible()));

    // Uma falha ao aplicar continua disponível para copiar depois da releitura.
    window.receive(&Status::ApplyFailed(Error::Hid("sem resposta".into())));
    window.receive(&Status::Ready(Lighting::fallback()));
    check(&|details| assert!(details.copied().contains("sem resposta")));
    window.destroy();
}

/// Tudo o que é interativo é alcançado com Tab; a prévia, que só mostra, não.
fn check_focus() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let window = open_window(preferences, |_| {});
    window.set_accent(Accent::Available(Rgb::new(0x35, 0x84, 0xe4)));
    window.receive(&Status::NoPermission);
    window.imp().lighting_page.offer(Change {
        brightness: Some(3),
        ..Change::default()
    });
    window.present();
    // Ao aplicar um breakpoint, a libadwaita oculta o conteúdo até o quadro
    // seguinte, e o foco se perde.
    wait_until("a janela se adaptar à largura", || {
        window.imp().switcher_bar.reveals() && window.imp().lighting_page.is_mapped()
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
    let controls = &window.imp().lighting_page;
    assert!(
        inside(window.imp().discard_button.upcast_ref()),
        "Descartar"
    );
    assert!(
        !inside(window.imp().apply_button.upcast_ref()),
        "Aplicar desativado fica fora"
    );
    assert!(
        inside(window.imp().connection_banner.upcast_ref()),
        "botão do aviso"
    );
    // Liga/desliga, efeito, cor do sistema, 10 cores, outra cor e brilho.
    let in_page = reached
        .iter()
        .filter(|focus| focus.is_ancestor(&**controls))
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
    window.destroy();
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
    let window = open_window(preferences, |_| {});
    let controls = &window.imp().lighting_page;
    window.set_default_size(700, 700);
    window.receive(&ready(9));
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
        assert!(
            window.imp().apply_button.is_sensitive() && window.imp().discard_button.is_sensitive()
        );
    };
    assert!(controls.child_focus(gtk::DirectionType::TabForward));
    controls.child_focus(gtk::DirectionType::TabForward);
    let before = focus().expect("um controle em foco");
    assert!(before.is_ancestor(&**controls));

    // Pelo atalho, com o foco no controle, e pelo botão. A gravação pode dar
    // certo, falhar ou ser interrompida pela desconexão.
    for by_button in [false, true] {
        for end in [ready(3), ready(9), Status::Disconnected] {
            let case = format!("{end:?}, botão: {by_button}");
            window.receive(&ready(9));
            edit();
            if by_button {
                assert!(window.imp().apply_button.grab_focus());
                window.imp().apply_button.emit_clicked();
            } else {
                controls.apply_action().activate(None);
            }
            wait(Duration::from_millis(100));
            assert!(
                !window.imp().apply_button.is_sensitive()
                    && !window.imp().discard_button.is_sensitive()
            );
            window.receive(&end);
            wait(Duration::from_millis(200));
            assert_eq!(focus().as_ref(), Some(&before), "aplicar: {case}");
        }
        window.receive(&ready(9));
        edit();
        if by_button {
            assert!(window.imp().discard_button.grab_focus());
            window.imp().discard_button.emit_clicked();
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
    assert!(window.imp().menu_button.grab_focus());
    let moved = focus();
    window.receive(&ready(3));
    wait(Duration::from_millis(200));
    assert_eq!(focus(), moved);
    assert_ne!(moved.as_ref(), Some(&before));
    window.destroy();
}

/// No menor tamanho, com texto normal e a 150%, nada passa da janela, e
/// Descartar e Aplicar aparecem em um lugar só.
fn check_sizes() {
    let settings = gtk::Settings::default().unwrap();
    let normal = settings.gtk_xft_dpi();
    for (scale, width, below) in [
        (100, MIN_SIZE.0, true),
        (100, 400, false),
        (150, MIN_SIZE.0, true),
    ] {
        settings.set_gtk_xft_dpi(normal * scale / 100);
        for page in ["lighting", "reaction"] {
            let case = format!("{page} em {width} px a {scale}%");
            let (preferences, _) = crate::settings::tests::in_memory();
            preferences.set_activation(gf75_core::Activation::Media);
            preferences.set_source_kind(crate::settings::SourceKind::Gradient);
            let window = open_window(preferences, |_| {});
            window.receive(&Status::NoPermission);
            window.imp().stack.set_visible_child_name(page);
            window.set_default_size(width, MIN_SIZE.1);
            window.present();
            wait_until("a janela se adaptar à largura", || {
                window.imp().switcher_bar.reveals() && window.imp().stack.is_mapped()
            });
            let size = (window.width(), window.height());
            assert_eq!(size, (width, MIN_SIZE.1), "{case}");

            // Sem ajustes, a barra de baixo não ocupa espaço.
            let bar = &window.imp().action_bar;
            assert!(!bar.is_revealed(), "{case}");
            window.imp().lighting_page.offer(Change {
                style: Effect::new(6).map(Style::Effect),
                brightness: Some(3),
                ..Change::default()
            });
            wait(Duration::from_millis(400));
            assert_eq!(bar.is_mapped() && bar.is_revealed(), below, "{case}");
            assert_eq!(window.imp().apply_button.is_mapped(), !below, "{case}");
            assert_eq!(window.imp().discard_button.is_mapped(), !below, "{case}");

            let view = window.content().unwrap();
            let (minimum, ..) = view.measure(gtk::Orientation::Horizontal, -1);
            let (height, ..) = view.measure(gtk::Orientation::Vertical, width);
            assert!(minimum <= width, "{case}: {minimum} px de largura");
            assert!(height <= MIN_SIZE.1, "{case}: {height} px de altura");
            window.destroy();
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
        let window = open_window(preferences, move |change: Change| {
            record.borrow_mut().push(change.color.unwrap());
        });
        (window, applied)
    };

    // Ao abrir, a cor só é oferecida. Trocas seguidas geram um só envio.
    let (window, applied) = open(true);
    window.receive(&ready(blue));
    window.set_accent(Accent::Available(orange));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), []);
    assert!(window.imp().lighting_page.has_edits());
    for color in [blue, orange, green] {
        window.set_accent(Accent::Available(color));
        // Uma releitura no meio não antecipa o envio.
        window.receive(&ready(blue));
    }
    assert_eq!(applied.take(), []);
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), [green]);

    // Se falhar, não insiste sozinho.
    window.receive(&Status::ApplyFailed(Error::Hid("falha".into())));
    window.receive(&ready(blue));
    window.receive(&ready(blue));
    assert_eq!(applied.take(), []);

    // Reconectar aplica uma vez, e só se a cor for outra.
    window.receive(&Status::Disconnected);
    window.receive(&Status::Reading);
    window.receive(&ready(blue));
    window.receive(&ready(blue));
    assert_eq!(applied.take(), [green]);
    window.receive(&Status::Bluetooth);
    window.receive(&ready(green));
    assert_eq!(applied.take(), []);

    // Uma troca com o teclado desconectado vale ao reconectar.
    window.receive(&Status::Disconnected);
    window.set_accent(Accent::Available(orange));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), []);
    window.receive(&ready(green));
    assert_eq!(applied.take(), [orange]);

    // Conectar antes de o portal responder também funciona.
    let (window, applied) = open(true);
    window.receive(&Status::Disconnected);
    window.receive(&ready(blue));
    assert_eq!(applied.take(), []);
    window.set_accent(Accent::Available(green));
    assert_eq!(applied.take(), [green]);

    // Iniciado sem janela, aplica já na primeira leitura.
    let (window, applied) = open(true);
    window.imp().sync_due.set(true);
    window.receive(&Status::Reading);
    window.set_accent(Accent::Available(green));
    window.receive(&ready(blue));
    assert_eq!(applied.take(), [green]);

    // Com a opção desligada, nada é enviado.
    let (window, applied) = open(false);
    window.imp().sync_due.set(true);
    window.receive(&ready(blue));
    for color in [green, orange] {
        window.set_accent(Accent::Available(color));
    }
    wait(SYNC_DELAY * 2);
    window.receive(&Status::Disconnected);
    window.receive(&ready(blue));
    assert_eq!(applied.take(), []);
    assert!(!window.imp().lighting_page.has_edits());

    // A cor do sistema vai sozinha, sem levar os ajustes pendentes.
    let (preferences, _) = crate::settings::tests::in_memory();
    preferences.set_sync(true);
    let sent = Rc::new(RefCell::new(Vec::new()));
    let record = sent.clone();
    let window = open_window(preferences, move |change: Change| {
        record.borrow_mut().push(change);
    });
    window.receive(&ready(blue));
    window.set_accent(Accent::Available(blue));
    window.imp().lighting_page.offer(Change {
        brightness: Some(2),
        ..Change::default()
    });
    window.set_accent(Accent::Available(green));
    wait(SYNC_DELAY * 2);
    assert_eq!(
        sent.take(),
        [Change {
            style: Some(Style::Fixed),
            color: Some(green),
            ..Change::default()
        }]
    );
    window.receive(&ready(green));
    assert!(
        window.imp().lighting_page.has_edits(),
        "o ajuste continua pendente"
    );
}

/// Com a reação só durante a mídia, a cor do sistema espera apenas enquanto a
/// reação está com os LEDs.
fn check_sync_with_reaction() {
    let blue = Rgb::new(0x35, 0x84, 0xe4);
    let green = Rgb::new(0x3a, 0x94, 0x4a);
    let orange = Rgb::new(0xed, 0x5b, 0x00);
    let ready = |color| {
        Status::Ready(Lighting {
            mode: Mode::Fixed,
            color: Some(color),
            brightness: 9,
            custom_slot: color,
            effects: Default::default(),
        })
    };
    let live = || {
        Some(Frame::off(
            &gf75_core::Layout::f75(),
            gf75_core::Accuracy::Exact,
        ))
    };
    let open = |activation| {
        let (preferences, _) = crate::settings::tests::in_memory();
        preferences.set_sync(true);
        preferences.set_activation(activation);
        let applied = Rc::new(RefCell::new(Vec::new()));
        let record = applied.clone();
        let window = open_window(preferences, move |change: Change| {
            record.borrow_mut().push(change.color.unwrap());
        });
        (window, applied)
    };
    let released = DIRECT_RELEASE_TIME + SYNC_DELAY;
    // Adianta o fim da espera, já conferida com o tempo real nos primeiros casos.
    let release = |window: &Window| {
        window.imp().released_at.set(Some(Instant::now()));
        window.sync_if_due();
    };

    // Sem mídia tocando, a troca vai para o teclado, mesmo com a janela fechada.
    let (window, applied) = open(Activation::Media);
    window.receive(&ready(blue));
    window.set_accent(Accent::Available(blue));
    window.set_accent(Accent::Available(green));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), [green]);
    window.receive(&ready(green));

    // Tocando, espera. Uma pausa curta, em que o teclado ainda não voltou ao
    // próprio efeito, não grava nada.
    window.show_live(live());
    window.set_accent(Accent::Available(orange));
    wait(SYNC_DELAY * 2);
    window.show_live(None);
    wait(SYNC_DELAY);
    window.show_live(live());
    wait(released);
    assert_eq!(applied.take(), []);

    // Na pausa de verdade, grava uma vez.
    window.show_live(None);
    assert_eq!(applied.take(), []);
    wait(released);
    assert_eq!(applied.take(), [orange]);

    // A música voltou bem na hora: sem aviso de erro, e a cor espera de novo.
    window.show_live(live());
    window.receive(&Status::ApplyFailed(Error::DirectModeActive));
    assert!(window.imp().failure.borrow().is_none());
    assert_eq!(applied.take(), []);
    window.show_live(None);
    release(&window);
    assert_eq!(applied.take(), [orange]);

    // O PC desligou com a mídia tocando e a cor pendente. No início com a sessão,
    // ela é aplicada já na primeira leitura.
    let (window, applied) = open(Activation::Media);
    window.imp().sync_due.set(true);
    window.set_accent(Accent::Available(green));
    window.receive(&ready(blue));
    assert_eq!(applied.take(), [green]);

    // Se a mídia já estiver tocando nesse início, espera a primeira pausa.
    let (window, applied) = open(Activation::Media);
    window.imp().sync_due.set(true);
    window.receive(&ready(blue));
    window.show_live(live());
    window.set_accent(Accent::Available(green));
    assert_eq!(applied.take(), []);
    window.show_live(None);
    release(&window);
    assert_eq!(applied.take(), [green]);

    // No modo "Sempre", só depois de desligar a reação.
    let (window, applied) = open(Activation::Always);
    window.receive(&ready(blue));
    window.set_accent(Accent::Available(blue));
    window.set_accent(Accent::Available(green));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), []);
    window.preferences().set_activation(Activation::Off);
    window.sync_if_due();
    assert_eq!(applied.take(), [green]);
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
        let window = open_window(preferences, move |change: Change| {
            record.borrow_mut().push(change.color);
        });
        window.receive(&ready(blue));
        (window, applied)
    };
    let warned = |window: &Window| window.imp().loss.borrow().is_some();

    // Nada é gravado quando a cor some, e o aviso aparece uma vez.
    let (window, applied) = open(true);
    window.present();
    wait(Duration::from_millis(200));
    window.set_accent(Accent::Unsupported);
    assert!(!warned(&window), "sem cor desde o início não é perda");
    window.set_accent(Accent::Available(blue));
    window.set_accent(Accent::Unset);
    assert!(warned(&window));
    window.imp().loss.take().unwrap().dismiss();
    window.set_accent(Accent::NoPortal);
    assert!(!warned(&window), "a mesma perda só é avisada uma vez");
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), []);
    assert!(window.preferences().sync() && !window.imp().lighting_page.has_edits());

    // De volta, a sincronização continua, e o aviso que restar sai da tela.
    window.set_accent(Accent::Available(green));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), [Some(green)]);
    window.receive(&ready(green));
    window.set_accent(Accent::Unset);
    assert!(warned(&window));
    window.set_accent(Accent::Available(green));
    assert!(!warned(&window));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), [], "a mesma cor não é gravada de novo");

    // Uma troca que some antes do envio não é gravada.
    window.set_accent(Accent::Available(blue));
    window.set_accent(Accent::Unset);
    wait(SYNC_DELAY * 2);
    assert_eq!(applied.take(), []);
    window.destroy();

    // Com a janela fechada, o aviso espera a próxima abertura.
    let (window, _) = open(true);
    window.set_accent(Accent::Available(blue));
    window.set_accent(Accent::Unset);
    assert!(!warned(&window));
    window.present();
    wait(Duration::from_millis(200));
    assert!(warned(&window));
    window.destroy();

    // Se a cor voltar antes disso, não há o que avisar.
    let (window, _) = open(true);
    window.set_accent(Accent::Available(blue));
    window.set_accent(Accent::Unset);
    window.set_accent(Accent::Available(blue));
    window.present();
    wait(Duration::from_millis(200));
    assert!(!warned(&window));
    window.destroy();

    // Sem seguir o sistema, não avisa. A reação que o segue avisa também.
    let (window, applied) = open(false);
    window.present();
    wait(Duration::from_millis(200));
    window.set_accent(Accent::Available(green));
    window.set_accent(Accent::Unset);
    assert!(!warned(&window));
    window
        .preferences()
        .set_activation(gf75_core::Activation::Always);
    window.set_accent(Accent::Available(green));
    window.set_accent(Accent::Unset);
    assert!(warned(&window));

    // Com a reação ligada, a retomada espera ela ser desligada.
    let (other, applied_on) = open(true);
    other
        .preferences()
        .set_activation(gf75_core::Activation::Always);
    other.set_accent(Accent::Available(blue));
    other.set_accent(Accent::Unset);
    other.set_accent(Accent::Available(green));
    wait(SYNC_DELAY * 2);
    assert_eq!(applied_on.take(), []);
    other
        .preferences()
        .set_activation(gf75_core::Activation::Off);
    other.sync_if_due();
    assert_eq!(applied_on.take(), [Some(green)]);
    assert_eq!(applied.take(), []);
    window.destroy();
    other.destroy();
}

/// Versão nova: aviso, marca no menu, novidades e "Ignorar esta versão".
fn check_updates() {
    use crate::update::tests::{RESPONSE, offline};
    let action = |window: &Window| {
        window
            .imp()
            .app_items
            .item_attribute_value(UPDATE_ITEM, gio::MENU_ATTRIBUTE_ACTION, None)
            .and_then(|action| action.get::<String>())
    };
    let open = |body: &str| {
        let (preferences, _) = crate::settings::tests::in_memory();
        let window = open_window(preferences.clone(), |_| {});
        window.set_updater(Rc::new(offline(preferences, body)));
        window.present();
        window
    };

    // Nada novo: só a opção no menu.
    let window = open("[]");
    assert!(!window.imp().update_banner.is_revealed());
    assert_eq!(action(&window).as_deref(), Some("win.check-updates"));
    assert!(!window.open_news());
    // Uma falha só aparece para quem pediu a verificação.
    window.check_updates(false);
    window.check_updates(true);
    window.check_updates(true);
    assert!(window.imp().asked.get());
    wait(Duration::from_millis(500));
    assert!(!window.imp().asked.get());
    assert!(window.imp().checking.borrow().is_none());
    assert!(!window.imp().updater.get().unwrap().is_checking());
    window.destroy();

    // Versão nova: o aviso dá lugar aos do teclado, mas o menu fica marcado.
    let window = open(RESPONSE);
    let items = window.imp().app_items.n_items();
    window.receive(&Status::Disconnected);
    assert!(!window.imp().update_banner.is_revealed());
    assert!(window.imp().menu_button.has_css_class("accent"));
    assert_eq!(action(&window).as_deref(), Some("win.news"));
    window.imp().connection_banner.set_revealed(false);
    assert!(window.imp().update_banner.is_revealed());
    assert!(window.imp().update_banner.title().contains("1.3.0"));
    assert!(window.open_news());

    // Ignorada: tudo volta ao normal, mas a lista ainda pode ser aberta.
    window
        .imp()
        .updater
        .get()
        .unwrap()
        .ignore(&gf75_core::Version::new(1, 3, 0));
    assert!(!window.imp().update_banner.is_revealed());
    assert!(!window.imp().menu_button.has_css_class("accent"));
    assert_eq!(action(&window).as_deref(), Some("win.check-updates"));
    assert_eq!(window.imp().app_items.n_items(), items);
    assert!(window.open_news());
    window.destroy();
}

/// Todo controle com rótulo tem uma tecla de acesso, sem repetir na janela. As duas
/// abas contam juntas, e os avisos, cada botão que podem mostrar.
fn check_access_keys() {
    /// Textos com tecla de acesso, por tecla. O mesmo texto pode aparecer duas vezes,
    /// como os botões que descem em janelas estreitas.
    fn collect(widget: &gtk::Widget, keys: &mut std::collections::BTreeMap<char, String>) {
        if let Some(label) = widget.downcast_ref::<gtk::Label>()
            && label.uses_underline()
            && let Some((_, rest)) = label.label().split_once('_')
            && let Some(key) = rest.chars().next()
        {
            let text = label.text().to_string();
            assert!(!text.contains('_'), "{text}");
            let other = keys.insert(key.to_ascii_lowercase(), text.clone());
            assert!(
                other.as_ref().is_none_or(|other| *other == text),
                "{key}: {other:?} e {text}"
            );
        }
        let mut child = widget.first_child();
        while let Some(widget) = child {
            // Aberto, um menu tem as próprias teclas.
            if !widget.is::<gtk::Popover>() {
                collect(&widget, keys);
            }
            child = widget.next_sibling();
        }
    }
    let (preferences, _) = crate::settings::tests::in_memory();
    let window = open_window(preferences.clone(), |_| {});
    let mut keys = std::collections::BTreeMap::new();
    for status in [
        Status::NoPermission,
        Status::Failed(Error::Ambiguous(2)),
        Status::Unrecognized(Mismatch::Descriptor),
    ] {
        window.receive(&status);
        collect(window.upcast_ref(), &mut keys);
    }
    // Duas abas, Aplicar, Descartar, cinco botões de avisos e dez linhas.
    assert_eq!(keys.len(), 19, "{keys:?}");

    let mut keys = std::collections::BTreeMap::new();
    let menu = window.imp().menu_button.popover().unwrap();
    collect(menu.upcast_ref(), &mut keys);
    assert_eq!(keys.len(), 4, "{keys:?}");

    let dialogs: [(adw::Dialog, usize); 2] = [
        (PreferencesDialog::new(&preferences).upcast(), 4),
        (DetailsDialog::default().upcast(), 1),
    ];
    for (dialog, count) in dialogs {
        let mut keys = std::collections::BTreeMap::new();
        // Fechado, o conteúdo ainda não está na árvore dele.
        collect(&dialog.child().unwrap(), &mut keys);
        assert_eq!(keys.len(), count, "{keys:?}");
    }

    // A tecla da linha chega ao controle dela.
    window.present();
    wait(Duration::from_millis(200));
    window.receive(&Status::Ready(Lighting::fallback()));
    let page = window.imp().lighting_page.imp();
    let row = page
        .brightness_scale
        .ancestor(adw::ActionRow::static_type());
    assert!(row.unwrap().mnemonic_activate(false));
    assert!(page.brightness_scale.has_focus());
    let row = page
        .brightness_scale
        .ancestor(adw::ActionRow::static_type());
    assert!(!row.unwrap().is_focusable());
    window.destroy();
}

fn check_background() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let app = adw::Application::builder()
        .application_id(crate::APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let window = open_window(preferences.clone(), |_| {});
    window.set_application(Some(&app));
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
    window.imp().writing.set(true);
    window.close();
    wait(Duration::from_millis(200));
    assert!(window.is_visible());
    window.imp().writing.set(false);

    // Desligada: fechar remove a única janela, o que encerra o app.
    window.close();
    wait(Duration::from_millis(200));
    assert!(app.windows().is_empty());
}

/// "Encerrar" acompanha a opção de segundo plano, no fim do menu.
fn check_menu() {
    let (preferences, _) = crate::settings::tests::in_memory();
    let window = open_window(preferences.clone(), |_| {});
    let actions = || {
        let menu = window.imp().menu_button.menu_model().unwrap();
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
    window.destroy();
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
    let window = open_window(preferences, |_| {});
    window.receive(&Status::Ready(Lighting::fallback()));
    window.set_application(Some(&app));

    // Gravando: o aviso mostra a janela, que nunca tinha aparecido.
    assert!(!window.is_visible());
    window.warn_writing();
    assert!(window.is_visible());

    window.imp().lighting_page.offer(Change {
        brightness: Some(3),
        ..Change::default()
    });
    assert!(window.imp().lighting_page.has_edits());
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

pub fn wait(time: Duration) {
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
    crate::i18n::init();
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
    check_banner_announcements();
    check_offline();
    check_untested();
    check_details();
    check_portal();
    check_sync();
    check_sync_with_reaction();
    check_loss();
    check_access_keys();
    check_background();
    check_updates();
    check_menu();
    check_quit();
    let window = adw::Window::new();
    window.present();
    crate::shortcuts_dialog::tests::check_shortcuts(&window, || {
        wait(Duration::from_millis(300));
    });
    window.destroy();
    crate::about_dialog::tests::check_about();
    crate::feedback::tests::check_feedback();
    crate::preferences_dialog::tests::check_dialog(|| wait(Duration::from_millis(100)));
}

/// Gera uma imagem de cada estado, para conferência visual:
///
/// `GF75_CAPTURAS=/tmp/telas cargo test -p gf75-gtk captura_as_telas -- --ignored`
///
/// Com `GF75_ESCALA=2`, as imagens saem no dobro do tamanho, como as de `data/screenshots`.
/// `GF75_TELAS=principal,claro` gera só essas telas.
#[test]
#[ignore = "precisa de uma sessão gráfica"]
fn captura_as_telas() {
    let dir = std::env::var("GF75_CAPTURAS").expect("defina GF75_CAPTURAS");
    let dir = std::path::Path::new(&dir);
    let scale = std::env::var("GF75_ESCALA").map_or(1.0, |scale| scale.parse().unwrap());
    adw::init().unwrap();
    crate::i18n::init();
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
        ("sem-dispositivos", Status::NoDeviceAccess),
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
    let only = std::env::var("GF75_TELAS").ok();
    for (name, status) in screens {
        if only
            .as_ref()
            .is_some_and(|only| !only.split(',').any(|screen| screen == name))
        {
            continue;
        }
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
        let window = open_window(preferences, |_| {});
        window.set_accent(match name {
            "modo-desconhecido" => Accent::NoPortal,
            "sem-cor-do-sistema" | "reacao-sem-cor-do-sistema" => Accent::Unsupported,
            _ => Accent::Available(Rgb::new(0x35, 0x84, 0xe4)),
        });
        if name.contains("nao-testada") {
            window.receive(&untested());
        } else if name == "detalhes" {
            window.receive(&Status::Revision(Some(Revision {
                usb: Some("1100".into()),
                known: true,
                features: Features {
                    effects: true,
                    direct: true,
                },
            })));
        }
        if name == "detalhes" {
            window.receive(&Status::States(States {
                system: Some(gf75_core::System::Windows),
                win_locked: Some(false),
                knob: Some(gf75_core::KnobMode::Office),
            }));
        }
        window.receive(&status);
        if name.starts_with("reacao") || name == "nao-testada-reacao" {
            window.imp().stack.set_visible_child_name("reaction");
        }
        if name == "reacao-ativa" {
            let settings = window.preferences().reaction();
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
            window.show_live(Some(frame.preview()));
        }
        if ["pendente", "estreita-ampliada"].contains(&name) {
            window.imp().lighting_page.offer(Change {
                color: Some(Rgb::new(0xff, 0x40, 0x80)),
                brightness: Some(6),
                ..Change::default()
            });
        }
        if ["atualizacao", "novidades"].contains(&name) {
            let updater = crate::update::tests::offline(
                window.preferences().clone(),
                crate::update::tests::RESPONSE,
            );
            window.set_updater(Rc::new(updater));
        }
        window.set_default_size(
            match name {
                "larga" => 1200,
                // Cabe inteiro, sem rolagem, nos dois idiomas.
                "preferencias" => 560,
                _ if name.starts_with("estreita") => 360,
                _ => 480,
            },
            match name {
                "larga" => 800,
                "estreita-alta" => 900,
                "reacao-cores" | "reacao-sem-cor-do-sistema" => 1300,
                _ if name.starts_with("estreita-ampliada") => 640,
                _ if name.starts_with("estreita") => MIN_SIZE.1,
                _ => 700,
            },
        );
        window.present();
        if name == "cor-do-sistema-perdida" {
            window.set_accent(Accent::Unset);
        }
        if name == "preferencias" {
            let (preferences, _) = crate::settings::tests::in_memory();
            PreferencesDialog::new(&preferences).present(Some(&window));
        }
        if name.starts_with("detalhes") || name.ends_with("detalhes") {
            window.open_details();
        }
        if name == "novidades" {
            window.open_news();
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
        snapshot.scale(scale, scale);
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
        window.destroy();
    }
}
