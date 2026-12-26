# Auditoria da interface

Auditoria de 2026-12-26 sobre a versão 0.7.0 (`a23e070`). Compara a interface com as GNOME
Human Interface Guidelines (HIG), a documentação atual do GTK4, da libadwaita e do gtk4-rs e os
requisitos da etapa. Nada foi corrigido ainda. Os padrões propostos estão em
[guia-interface.md](guia-interface.md).

## Resumo

A base é boa: janela, diálogos, avisos e linhas de preferências já são da libadwaita, nenhum
widget antigo é usado e a interface não trava com o teclado, a rede ou o áudio. **Nenhum problema
crítico foi encontrado.**

| Categoria | Crítico | Importante | Sugestão |
|---|---|---|---|
| HIG | 0 | 6 | 6 |
| Acessibilidade | 0 | 5 | 4 |
| GTK/libadwaita | 0 | 3 | 4 |
| Consistência | 0 | 3 | 3 |

Os pontos de maior efeito para quem usa:

1. **Aplicar** e **Descartar** não têm atalho, e o foco se perde depois de aplicar.
2. Algumas falhas mostram texto técnico, como bytes ou a estrutura interna do erro.
3. Em janela estreita com texto ampliado, o botão de fechar sai da tela.
4. As legendas da prévia têm pouco contraste.

Os de maior custo são os templates e o gettext, que hoje não existem no projeto.

**Gravidade.** *Crítico*: impede uma tarefa ou põe dados em risco. *Importante*: atrapalha parte
dos usuários, contraria a HIG de forma clara ou descumpre um requisito da etapa. *Sugestão*:
melhoria sem prejuízo direto.

## Como foi verificado

- Leitura de todo o `gf75-gtk`, das partes do `gf75-core` usadas por ele, dos metadados e da CI.
- `cargo fmt`, `cargo clippy -D warnings`, 259 testes e `make check-data`: sem falhas.
- Compilação com as APIs do GTK 4.22 e da libadwaita 1.9 (`gtk/v4_22,adw/v1_9`). Com o `v4_10`
  usado hoje, o compilador esconde as descontinuações posteriores.
- Capturas em português e inglês, nos temas claro e escuro, em alto contraste e com texto a
  150%, em uma cópia do projeto, sem acesso ao teclado.
- Tab enviado como tecla real e árvore de acessibilidade (AT-SPI) lida em um GNOME Shell isolado,
  no GTK 4.22.4 e na libadwaita 1.9.1.

**Não verificado:** a leitura em voz alta com o Orca e a inspeção com o Accerciser, que não está
instalado. A árvore AT-SPI, a mesma que os dois usam, foi lida na aba Iluminação e nos Detalhes do
teclado. O percurso com Tab foi confirmado do início da página até a grade de cores. Uma sessão
com o Orca continua necessária (#82).

## Restrição de versão

O app aceita a libadwaita 1.5 e o GTK 4.14, do Ubuntu 24.04
([libadwaita](https://launchpad.net/ubuntu/noble/+source/libadwaita-1),
[GTK](https://launchpad.net/ubuntu/noble/+source/gtk4)). Por isso, as correções não podem depender
diretamente destes recursos:

| Recurso | Desde |
|---|---|
| [`AdwButtonRow`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/class.ButtonRow.html), [`AdwSpinner`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/class.Spinner.html) | libadwaita 1.6 |
| [`AdwToggleGroup`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/class.ToggleGroup.html), [`AdwWrapBox`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/class.WrapBox.html) | libadwaita 1.7 |
| [`AdwShortcutsDialog`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/class.ShortcutsDialog.html) | libadwaita 1.8 |
| [`var()` no CSS](https://docs.gtk.org/gtk4/css-properties.html) | GTK 4.16 |

A última linha afeta o requisito de usar as variáveis de cor: `var(--accent-bg-color)` não funciona
na versão mínima. O guia propõe classes de estilo e a cor de texto do próprio widget.

## HIG

### HIG-01 · Importante · Falhas mostram detalhes internos

- **Onde:** [i18n.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/i18n.rs) (`describe`, `describe_in_english`),
  [error.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-core/src/error.rs), usados nos avisos de
  [window.rs:293](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L293) e
  [window.rs:642](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L642).
- **Problema:** em inglês, o aviso inclui o erro formatado com `{error:?}`. Em português, usa o
  texto do núcleo, como "assinatura 5a a5 ausente em…". Outros textos citam "regra do sistema" e
  "portal do sistema" ([palette.rs:36](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/palette.rs#L36),
  [session.rs:127](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/session.rs#L127)).
- **Correção:** uma frase simples por situação e o que fazer. O detalhe técnico vai para o log e
  para os Detalhes do teclado, com opção de copiar para o relato.
- **Fonte:** [Writing Style, Terminology](https://developer.gnome.org/hig/guidelines/writing-style.html):
  usar termos conhecidos de quem usa, e não os do sistema por baixo.

### HIG-02 · Importante · Avisos longos ou passageiros demais

- **Onde:** [window.rs:642](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L642) (`show_connection`).
- **Problema:** "Lendo o teclado…" é um estado curto e faz a faixa aparecer e sumir a cada conexão.
  O aviso de revisão não testada ocupa duas linhas em 480 px e três com texto ampliado.
- **Correção:** mostrar a leitura na linha do teclado, como subtítulo. Encurtar o aviso para
  "Revisão não testada: efeitos limitados", com a explicação nos Detalhes, onde ela já está.
- **Fonte:** [Banners](https://developer.gnome.org/hig/patterns/feedback/banners.html): não usar para
  estados de curta duração; título curto, sem explicações longas.

### HIG-03 · Importante · Menu principal sem grupos e com "Encerrar"

- **Onde:** [window.rs:468](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L468) (`view`).
- **Problema:** os seis itens ficam em um só grupo, com Preferências no topo. A HIG pede os itens
  padrão juntos, no fim do menu, e diz que o menu não deve ter Fechar nem Encerrar.
- **Correção:** um grupo com Detalhes do teclado e Verificar atualizações, e outro com
  Preferências, Atalhos de teclado e Sobre o GF75. "Encerrar" aparece só com **Continuar em segundo
  plano** ligado, porque nesse caso fechar a janela não encerra o app. A HIG não trata de apps em
  segundo plano. O GNOME os lista no menu do sistema, com um botão para fechar, mas, segundo as
  [notas do GNOME 44](https://release.gnome.org/44/), só os do Flatpak.
- **Fonte:** [Menus](https://developer.gnome.org/hig/patterns/controls/menus.html).

### HIG-04 · Importante · Cores fixas na prévia do teclado

- **Onde:** [preview.rs:57](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/preview.rs#L57) (`Palette::new`) e o contorno das
  amostras em [palette.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/palette.rs) (`swatch`).
- **Problema:** gabinete, teclas, bordas e knob usam tons de cinza fixos, um conjunto por tema. Em
  alto contraste, só a espessura das bordas muda: a do gabinete, com 8% de opacidade, quase não
  aparece.
- **Correção:** derivar os tons de `widget.color()` com transparências, que acompanham tema e alto
  contraste. As cores dos LEDs e das amostras continuam fixas, porque são dados do teclado.
- **Fonte:** [UI Styling](https://developer.gnome.org/hig/guidelines/ui-styling.html),
  [`gtk_widget_get_color`](https://docs.gtk.org/gtk4/method.Widget.get_color.html). A alternativa
  [`lookup_color`](https://docs.gtk.org/gtk4/method.StyleContext.lookup_color.html) está
  descontinuada desde o GTK 4.10.

### HIG-05 · Importante · Conteúdo cortado em janela estreita com texto ampliado

- **Onde:** [window.rs:739](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L739) (`breakpoints`) e a barra de título.
- **Problema:** com 360 px e texto a 150%, Descartar, Aplicar e o menu passam da largura da janela.
  O botão de fechar some, e a prévia e o aviso são cortados. Com texto normal, tudo cabe.
- **Correção:** abaixo de uma largura em `sp`, levar Descartar e Aplicar para uma barra inferior,
  visível só com ajustes pendentes. Reduzir a altura mínima de 360 para 294.
- **Fonte:** [Scaling & Adaptiveness](https://developer.gnome.org/hig/guidelines/adaptive.html)
  (360×294 para telas de celular),
  [Accessibility](https://developer.gnome.org/hig/guidelines/accessibility.html) (teste com texto
  grande).

### HIG-06 · Sugestão · Pontuação, apóstrofos e capitalização

- **Onde:** [dialog.rs:63](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/dialog.rs#L63) e
  [:103](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/dialog.rs#L103), [window.rs:435](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L435),
  [reaction.rs:108](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/reaction.rs#L108) e
  [:169](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/reaction.rs#L169), [controls.rs:556](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/controls.rs#L556).
- **Problema:** frases únicas com ponto final; apóstrofo reto (`computer's`) em alguns textos e
  curvo (`What’s New`) em outros; itens de lista em inglês com maiúsculas de título (`While Media
  Plays`), que a HIG pede como frase.
- **Correção:** seguir as regras de texto do guia. As reticências já estão corretas.
- **Fonte:** [Writing Style](https://developer.gnome.org/hig/guidelines/writing-style.html),
  [Typography](https://developer.gnome.org/hig/guidelines/typography.html),
  [Drop-Down Lists](https://developer.gnome.org/hig/patterns/controls/drop-downs.html).

### HIG-07 · Sugestão · Texto cita o GNOME em qualquer ambiente

- **Onde:** [reaction.rs:86](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/reaction.rs#L86).
- **Problema:** "O GNOME o mostra…" também aparece no KDE e em outros ambientes.
- **Correção:** "O sistema pode mostrá-lo enquanto o som é lido. O microfone não é usado."
- **Fonte:** [Writing Style](https://developer.gnome.org/hig/guidelines/writing-style.html).

### HIG-08 · Sugestão · Detalhes do teclado usam a janela de preferências

- **Onde:** [details.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/details.rs) (`Details::new`).
- **Problema:** `AdwPreferencesDialog` é para preferências, e esta janela só mostra informações.
- **Correção:** `AdwDialog` com `AdwToolbarView` e a mesma `AdwPreferencesPage`, como nas Novidades.
- **Fonte:** [`AdwPreferencesDialog`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/class.PreferencesDialog.html).

### HIG-09 · Sugestão · Grupo sem título nas Preferências

- **Onde:** [dialog.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/dialog.rs) (`build`, `add_updates`).
- **Problema:** só o segundo grupo tem título.
- **Correção:** chamar o primeiro de "Segundo plano".
- **Fonte:** [Boxed Lists](https://developer.gnome.org/hig/patterns/containers/boxed-lists.html).

### HIG-10 · Sugestão · Ícone do app com gradiente e muito detalhe

- **Onde:** [br.dev.vinicgobbi.gf75.svg](../data/icons/br.dev.vinicgobbi.gf75.svg).
- **Problema:** as 20 teclas têm gradiente, sombra e reflexo. A HIG pede cor lisa em superfícies
  retas e pouco detalhe, que se perde a 32 px.
- **Correção:** menos teclas, cada uma com uma cor lisa da paleta do GNOME. O formato, o perfil
  inferior e o ícone simbólico já seguem as diretrizes.
- **Fonte:** [App Icons](https://developer.gnome.org/hig/guidelines/app-icons.html).

### HIG-11 · Importante · Pergunta ao encerrar aberta na janela escondida

- **Onde:** [main.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/main.rs) (`quit`) e
  [window.rs:431](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L431) (`confirm_discard`, `warn_writing`).
- **Problema:** com a janela escondida e ajustes pendentes, encerrar pela lista de apps em segundo
  plano do sistema abre "Descartar ajustes?" onde ninguém vê, e o app continua aberto. O mesmo vale
  para o aviso de gravação em andamento. Visto no código, ainda sem teste.
- **Correção:** mostrar a janela antes da pergunta ou do aviso.
- **Fonte:** [Dialogs](https://developer.gnome.org/hig/patterns/feedback/dialogs.html): o diálogo tem
  sempre uma janela por trás.

### HIG-12 · Sugestão · Sem status na lista de apps em segundo plano

- **Onde:** [session.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/session.rs).
- **Problema:** no Flatpak, a lista do sistema mostra o app sem dizer o que ele faz.
- **Correção:** enviar uma frase curta, como "Sincronizando a cor do teclado", com `SetStatus`.
  Opcional.
- **Fonte:** [portal Background](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Background.html).

## Acessibilidade

### A11Y-01 · Importante · O foco se perde ao aplicar

- **Onde:** [controls.rs:339](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/controls.rs#L339) (`connect`).
- **Problema:** ao aplicar, o botão e a página inteira ficam desativados. O foco deixa de existir e
  não volta quando o teclado responde. Quem usa só o teclado recomeça do início da janela.
- **Correção:** guardar o controle em foco e devolvê-lo quando a página for reativada. Só a
  interface muda; o envio ao teclado continua igual.
- **Fonte:** [Keyboard](https://developer.gnome.org/hig/guidelines/keyboard.html).

### A11Y-02 · Importante · Aplicar e Descartar sem ação nem atalho

- **Onde:** [main.rs:48](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/main.rs#L48),
  [controls.rs:339](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/controls.rs#L339).
- **Problema:** as duas ações principais existem só como clique de botão. A lista de atalhos tem
  quatro itens e não inclui F10.
- **Correção:** ações `win.apply` (Ctrl+S, o atalho padrão para salvar) e `win.discard`
  (Shift+Ctrl+Z ou sem atalho, a decidir na issue), ligadas aos botões por `action-name` e
  listadas nos atalhos. Incluir F10 na lista e avaliar F1 para a ajuda.
- **Decisão (#80):** Descartar fica sem atalho, porque a HIG reserva Shift+Ctrl+Z para refazer. F1
  também não entra: ele abre a ajuda do app, que o GF75 não tem.
- **Fonte:** [Keyboard](https://developer.gnome.org/hig/guidelines/keyboard.html) (atalhos para as
  ações mais comuns), [Standard Keyboard Shortcuts](https://developer.gnome.org/hig/reference/keyboard.html).

### A11Y-03 · Importante · Nenhuma tecla de acesso

- **Onde:** todos os botões, menus e linhas; `use_underline` não é usado.
- **Problema:** segurar Alt não destaca nenhum controle.
- **Correção:** definir teclas de acesso nos botões, no menu e nas linhas, sem repetir na mesma
  janela e traduzidas junto com o texto. Fazer com o gettext (GTK-02).
- **Fonte:** [Keyboard, Access Keys](https://developer.gnome.org/hig/guidelines/keyboard.html): sempre
  que possível, todo componente com rótulo deve ter uma.

### A11Y-04 · Importante · Legendas da prévia com pouco contraste

- **Onde:** [preview.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/preview.rs) (`draw`, `legend`).
- **Problema:** a legenda é misturada com a cor da luz. Com brilho máximo, o contraste calculado vai
  de 2,7:1 (branco, amarelo, ciano, verde) a 3,7:1 (azul), abaixo dos 4,5:1 da WCAG para texto
  pequeno. O tamanho é uma fração da tecla, cerca de 6 px na janela padrão, e não acompanha o texto
  ampliado.
- **Correção:** não misturar a cor da luz na legenda, como já ocorre em alto contraste, e escolher
  tinta clara ou escura conforme a tecla. Esconder as legendas quando ficarem pequenas demais.
- **Fonte:** [Typography](https://developer.gnome.org/hig/guidelines/typography.html),
  [WCAG 2.2, 1.4.3](https://www.w3.org/TR/WCAG22/#contrast-minimum). A HIG não define um valor.

### A11Y-05 · Importante · Gradiente em uso só é indicado visualmente

- **Onde:** [reaction.rs:138](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/reaction.rs#L138).
- **Problema:** a linha "Várias cores" mostra a escolha pela opacidade de um ícone. Pelo código, o
  leitor de tela não sabe se ela está marcada.
- **Correção:** usar um `GtkCheckButton` em grupo com as outras cores, ou expor o estado com
  `update_state`. Conferir com o Orca.
- **Fonte:** [GTK, Accessibility](https://docs.gtk.org/gtk4/section-accessibility.html).

### A11Y-06 · Sugestão · Descrição da prévia muda a cada quadro

- **Onde:** [preview.rs:206](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/preview.rs#L206) (`set_scene`).
- **Problema:** com a reação ao áudio, a descrição acessível é refeita até 15 vezes por segundo, nas
  duas abas. O brilho máximo faz parte do texto, então ele muda quase sempre. O efeito no Orca não
  foi medido.
- **Correção:** durante a reação, uma descrição fixa, "Reagindo ao áudio".
- **Fonte:** [GTK, Accessibility](https://docs.gtk.org/gtk4/section-accessibility.html).

### A11Y-07 · Sugestão · Cor lida em hexadecimal

- **Onde:** [preview.rs:493](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/preview.rs#L493) (`describe_frame`).
- **Problema:** fora das cores predefinidas, a leitura é "Todas as teclas em #3584E4".
- **Correção:** dizer a cor predefinida mais próxima, como "tom de azul".
- **Fonte:** [Accessibility](https://developer.gnome.org/hig/guidelines/accessibility.html) (nomes
  curtos e descritivos).

### A11Y-08 · Sugestão · Duas paradas de Tab para o mesmo controle

- **Onde:** [controls.rs:672](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/controls.rs#L672) (`scale_row`) e "Outra cor".
- **Problema:** a linha e o controle dentro dela recebem foco. O brilho e a velocidade também não
  mostram o valor em número.
- **Correção:** tirar o foco da linha quando ela tem um controle próprio e mostrar o valor ao lado.
- **Fonte:** [Boxed Lists](https://developer.gnome.org/hig/patterns/containers/boxed-lists.html): o
  controle recebe foco, a linha não.

### A11Y-09 · Sugestão · Nada avisa que os ajustes foram aplicados

- **Onde:** [window.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs) (`show_status`).
- **Problema:** o sucesso só é percebido porque os botões mudam.
- **Correção:** anunciar com `gtk_accessible_announce`, disponível na versão mínima (GTK 4.14).
- **Fonte:** [`announce`](https://docs.gtk.org/gtk4/method.Accessible.announce.html).

## GTK e libadwaita

### GTK-01 · Importante · Interface toda montada em código

- **Onde:** [controls.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/controls.rs), [reaction.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/reaction.rs),
  [details.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/details.rs), [dialog.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/dialog.rs),
  [news.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/news.rs), [window.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs).
- **Problema:** não há template nem GResource. As telas são structs com `Rc` e callbacks, e a janela
  de atalhos é um XML montado com `format!`. Só a prévia é uma subclasse. O estado chega aos widgets
  por atualização manual em `render` e `refresh`.
- **Correção:** um `.ui` por tela no GResource, com subclasse e `CompositeTemplate`. Propriedades
  GObject para o estado simples. O `Draft` do núcleo continua como fonte do estado da iluminação.
- **Fonte:** [gtk4-rs, Composite Templates](https://gtk-rs.org/gtk4-rs/stable/latest/book/composite_templates.html).

### GTK-02 · Importante · Textos sem gettext

- **Onde:** [i18n.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/i18n.rs) e quase 200 usos de `tr(inglês, português)`.
- **Problema:** um terceiro idioma exigiria mudar todas as chamadas. Várias frases são montadas por
  partes, como `"{} {}, {} {percent}%"`, o que impede reordenar as palavras. O português de Portugal
  recebe o app em português, mas o `.desktop` e o `metainfo.xml` em inglês.
- **Correção:** textos de origem em inglês, `po/pt_BR.po`, frases inteiras com marcadores nomeados e
  a tradução do `.desktop` e do `metainfo.xml` pelo mesmo arquivo. Exige a dependência `gettext-rs`:
  a `glib` tem [`dgettext`](https://docs.gtk.org/glib/func.dgettext.html), mas não a função que
  indica a pasta das traduções.
- **Atenção:** o `xgettext` 0.23.2 do Ubuntu 26.04 não lê Rust. A ferramenta de extração precisa ser
  definida na issue.
- **Fonte:** [Writing Style, Translations](https://developer.gnome.org/hig/guidelines/writing-style.html).

### GTK-03 · Importante · Janela de atalhos descontinuada

- **Onde:** [window.rs:1008](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L1008).
- **Problema:** `GtkShortcutsWindow` está descontinuada desde o GTK 4.18 e sai no GTK 5. É a **única**
  API descontinuada do projeto.
- **Correção:** `AdwShortcutsDialog` em um `.ui`, carregado só com a libadwaita 1.8 ou mais nova, e
  a janela atual como reserva nas versões anteriores. Validar que o `GtkBuilder` encontra o tipo sem
  compilar com `v1_8`.
- **Fonte:** [`GtkShortcutsWindow`](https://docs.gtk.org/gtk4/class.ShortcutsWindow.html),
  [`AdwShortcutsDialog`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/class.ShortcutsDialog.html).

### GTK-04 · Sugestão · Preferências sem bindings

- **Onde:** [dialog.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/dialog.rs), [reaction.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/reaction.rs).
- **Problema:** o GSettings e o schema próprio já existem, mas cada linha lê e grava à mão. Com o
  diálogo aberto, uma mudança externa não aparece nele.
- **Correção:** `settings.bind` nas opções diretas: verificação de atualizações, versões de teste e
  tempo de silêncio. Segundo plano e início automático continuam manuais, porque dependem de
  autorização.
- **Fonte:** [`g_settings_bind`](https://docs.gtk.org/gio/method.Settings.bind.html).

### GTK-05 · Sugestão · Leitura manual do metainfo na janela Sobre

- **Onde:** [news.rs:225](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/news.rs#L225), [dialog.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/dialog.rs).
- **Problema:** as notas são extraídas do XML linha a linha, e nome, versão e links são repetidos em
  código.
- **Correção:** `AboutDialog::from_appdata`, disponível na libadwaita 1.5, com o metainfo no
  GResource. Conferir o idioma das notas e as versões beta (`~`).
- **Fonte:** [`new_from_appdata`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/ctor.AboutDialog.new_from_appdata.html).

### GTK-06 · Sugestão · Referências fracas escritas à mão

- **Onde:** 33 usos de `Rc::downgrade`.
- **Problema:** nenhum ciclo foi encontrado, mas cada closure repete `downgrade` e `upgrade`.
- **Correção:** `glib::clone!` com `#[weak]`, junto com a troca para subclasses.
- **Fonte:** [gtk4-rs, Memory Management](https://gtk-rs.org/gtk4-rs/stable/latest/book/g_object_memory_management.html).

### GTK-07 · Sugestão · Arquivos pequenos lidos na thread principal

- **Onde:** [update.rs:56](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/update.rs#L56) e
  [:139](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/update.rs#L139), [session.rs:43](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/session.rs#L43).
- **Problema:** o cache das versões e o arquivo de início automático usam `std::fs`. São arquivos
  locais e pequenos, sem travamento percebido.
- **Correção:** `gio::spawn_blocking` ou as funções assíncronas do `gio::File`.
- **Fonte:** [gtk4-rs, Main Event Loop](https://gtk-rs.org/gtk4-rs/stable/latest/book/main_event_loop.html).

## Consistência

### CON-01 · Importante · Verificações da interface fora da CI

- **Onde:** [window.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs) (`captura_as_telas`), [ci.yml](../.github/workflows/ci.yml).
- **Problema:** todas as verificações de widgets estão em um teste manual (`#[ignore]`), misturadas
  às capturas. O `check_focus` passou no Broadway, mas falhou no GNOME Shell isolado, onde o Tab real
  funciona: o resultado depende do ambiente. Ele também não usa os breakpoints da janela real.
- **Correção:** separar verificações e capturas e rodar as verificações na CI com
  `gtk4-broadwayd`, que já funcionou nesta auditoria. Fazer isso **antes** das refatorações.
- **Fonte:** requisito da etapa de manter os testes passando.

### CON-02 · Importante · Seção de cores duplicada

- **Onde:** [controls.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/controls.rs) e [reaction.rs](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/reaction.rs).
- **Problema:** cor do sistema, grade e "Outra cor" são montadas e tratadas duas vezes, assim como a
  troca da prévia entre o estado parado e a reação.
- **Correção:** um widget `ColorSection` e a lógica parado/ao vivo dentro da prévia.
- **Fonte:** requisito de consistência da etapa.

### CON-03 · Importante · Nomes e módulos sem padrão

- **Onde:** `crates/gf75-gtk/src`.
- **Problema:** `window.rs` tem cerca de 1.050 linhas de código e 1.000 de testes, e guarda o estado
  em variáveis globais da thread. `preferences.rs` é o armazenamento, e o diálogo de preferências
  está em `dialog.rs`, junto com o Sobre. As telas se chamam `Controls`, `ReactionPage`, `Details` e
  `dialog()`.
- **Correção:** a organização do guia, com um módulo e um `.ui` por tela.
- **Fonte:** requisito de consistência da etapa.

### CON-04 · Sugestão · Falha ao abrir links é ignorada

- **Onde:** [window.rs:942](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L942), [news.rs:124](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/news.rs#L124).
- **Problema:** sem navegador, o clique não faz nada. Os avisos também são criados de quatro formas,
  algumas interpretando marcação.
- **Correção:** uma função única para abrir links e outra para mostrar toasts, sem marcação.
- **Fonte:** [`GtkUriLauncher`](https://docs.gtk.org/gtk4/class.UriLauncher.html).

### CON-05 · Sugestão · Comentários fora do lugar

- **Onde:** [controls.rs:5](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/controls.rs#L5) (chamada de `tr` dentro do comentário) e
  [window.rs:1052](https://github.com/vinicgobbi/gf75/blob/a23e0703a69b26f21c6dc1787f7185259011695a/crates/gf75-gtk/src/window.rs#L1052) (descrição de algo que não existe mais).
- **Correção:** corrigir junto com CON-03.

### CON-06 · Sugestão · Documentação e capturas desatualizadas

- **Onde:** [README.md:29](../README.md#L29) e `data/screenshots/preferencias.png` e `preferences.png`.
- **Problema:** o README diz que o subtítulo da janela avisa dos ajustes pendentes, mas hoje o aviso é
  a marca na aba. As capturas das Preferências são de antes do grupo Atualizações.
- **Correção:** atualizar o texto e refazer as capturas no fim da etapa.

## O que já está conforme

- **Estrutura:** `AdwApplicationWindow`, `AdwHeaderBar`, `AdwToolbarView`, `AdwBreakpoint` e as páginas
  de preferências, que já limitam a largura do conteúdo.
- **Componentes:** `AdwBanner`, `AdwToast`, `AdwAlertDialog`, `AdwAboutDialog`, `AdwSwitchRow`,
  `AdwComboRow` e `AdwSpinRow`. Nenhum `GtkTreeView`, `GtkComboBox` ou `GtkDialog`.
- **Aparência:** claro, escuro, alto contraste e cor de destaque funcionam, exceto na prévia (HIG-04).
- **Nomes acessíveis:** presentes em todos os controles lidos, inclusive na prévia, que tem papel de
  imagem, nome e descrição.
- **Assincronia:** teclado e áudio em thread própria, cor do sistema em outra, rede e portal de
  segundo plano assíncronos. A única espera na thread principal é ao encerrar com uma gravação em
  andamento, de propósito e com limite.
- **Separação:** o `gf75-core` não depende do GTK. No `gf75-gtk`, só `worker.rs` abre o teclado, pela
  API do núcleo e fora da thread da interface. Ele não deve ser movido nesta etapa, para não tocar na
  comunicação.
- **Metadados:** App ID em DNS reverso; `.desktop` e `metainfo.xml` válidos, este também com
  `--pedantic`.
- **CI:** `cargo fmt --check`, `cargo clippy -D warnings` e a validação do `.desktop` e do
  `metainfo.xml` **já rodam** em [ci.yml](../.github/workflows/ci.yml). Este entregável só precisa dos
  complementos de CON-01.

**Exceções aceitas:** duas abas no lugar das três a cinco
[recomendadas](https://developer.gnome.org/hig/patterns/nav/view-switchers.html), porque são duas
funções independentes; nome "GF75", que
[contraria a regra](https://developer.gnome.org/hig/guidelines/app-naming.html) do prefixo G, mas já é
público; botão Aplicar, porque cada mudança é gravada no teclado.

## Divisão em issues

Milestone **M11: Interface e acessibilidade**, branch `feat/m11-interface`. Em cada
categoria, da maior para a menor gravidade. Nenhuma altera a comunicação com o teclado.

| # | Issue | Achados | Gravidade | Depende de |
|---|---|---|---|---|
| | **HIG** | | | |
| #74 | Simplificar os avisos e as mensagens de erro | HIG-01, HIG-02 | Importante | – |
| #75 | Adaptar a janela estreita ao texto ampliado | HIG-05 | Importante | #86 |
| #76 | Desenhar a prévia com as cores do tema e legendas legíveis | HIG-04, A11Y-04 | Importante | – |
| #77 | Reorganizar o menu principal e o encerramento | HIG-03, HIG-11, HIG-12 | Importante | – |
| #78 | Revisar textos, Detalhes e Preferências | HIG-06 a HIG-09 | Sugestão | – |
| #79 | Simplificar o ícone do app | HIG-10 | Sugestão | – |
| | **Acessibilidade** | | | |
| #80 | Criar ações e atalhos para Aplicar e Descartar, sem perder o foco | A11Y-01, A11Y-02 | Importante | #86 |
| #81 | Expor estados e descrições ao leitor de tela | A11Y-05 a A11Y-09 | Importante | – |
| #82 | Validar com Orca e Accerciser | todos os A11Y | Importante | #80, #81, #84, #85 |
| | **GTK/libadwaita** | | | |
| #83 | Criar o GResource e migrar os diálogos e os atalhos | GTK-01, GTK-03, GTK-05 | Importante | #86 |
| #84 | Migrar a janela e as abas para templates | GTK-01, GTK-04, GTK-06, CON-02 | Importante | #83, #87 |
| #85 | Traduzir com gettext e definir teclas de acesso | GTK-02, A11Y-03 | Importante | #74, #78, #84 |
| | **Consistência** | | | |
| #86 | Rodar as verificações da interface na CI | CON-01 | Importante | – |
| #87 | Reorganizar os módulos da interface | CON-03, CON-05 | Importante | #86 |
| #88 | Unificar links, avisos e acesso a arquivos | CON-04, GTK-07 | Sugestão | #87 |
| #89 | Atualizar README e capturas | CON-06 | Sugestão | todas |

**Ordem de execução:** #86 → #80, #74, #75, #76, #77, #81 → #87, #83, #84 → #78, #85 → #88, #79, #82, #89. A CI vem primeiro,
para proteger as refatorações. As correções que o usuário percebe vêm antes dos templates, e o gettext
só entra com os textos revisados.

## Decisões

Tomadas em 2026-12-26:

1. **Formato das telas:** `.ui`, que não exige ferramenta nova na CI nem nos pacotes.
2. **gettext:** dependência `gettext-rs` aprovada.
3. **Versão mínima:** continua a libadwaita 1.5.
4. **"Encerrar" no menu:** só com o segundo plano ligado. Ctrl+Q funciona sempre.
