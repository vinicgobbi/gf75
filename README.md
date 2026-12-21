# gf75

Aplicativo nativo para Linux que controla a iluminação RGB do teclado
**Epomaker x Aula F75**, com sincronização com a cor de destaque (accent color)
do GNOME. Escrito em Rust com GTK4 e libadwaita.

![Janela principal do gf75, com as opções de cor e brilho](data/screenshots/principal.png)

> **Situação:** em desenvolvimento, a caminho da versão 0.1.0. Por enquanto, é
> preciso compilar o app.

## Recursos

- Detecção do teclado e do modo de conexão
- Cores predefinidas e seletor de cor livre
- Sincronização com o accent color do GNOME, via XDG Desktop Portal
- Execução em segundo plano e início automático, ambos opcionais
- Brilho e liga/desliga dos LEDs

## Conexões

| Modo | Suporte |
|---|---|
| Cabo USB | Controle da iluminação |
| Dongle 2.4 GHz | Apenas detecção |
| Bluetooth | Apenas detecção |

## Segurança

O gf75 não altera firmware nem envia comandos de bootloader. Somente comandos de
iluminação documentados e validados são usados, sem necessidade de root. Veja o
[protocolo](docs/protocolo.md).

## Compilar e executar

É preciso ter o Rust 1.92 ou mais recente e os pacotes de desenvolvimento do GTK4 e
da libadwaita 1.5 ou mais recente. No Ubuntu 24.04 e posteriores:

```sh
sudo apt install libgtk-4-dev libadwaita-1-dev
cargo run -p gf75-gtk
```

## Instalar

Para instalar em `/usr/local`, com o atalho no menu e a regra udev:

```sh
make
sudo make install
```

Depois, desconecte e reconecte o cabo do teclado.

Para remover, primeiro desligue **Iniciar com a Sessão** nas preferências do app e
escolha **Encerrar** no menu. Em seguida:

```sh
sudo make uninstall
```

As preferências ficam na sua conta. Para apagá-las também:

```sh
dconf reset -f /br/dev/vinicgobbi/gf75/
```

## Acesso ao teclado

Por padrão, só o root acessa o canal de iluminação. A regra udev libera esse acesso
para o usuário com a sessão ativa, apenas no cabo USB.

O `sudo make install` já instala a regra. Para rodar sem instalar, ou no Flatpak, que
não pode alterar o sistema, baixe
[`70-gf75.rules`](https://raw.githubusercontent.com/vinicgobbi/gf75/main/data/udev/70-gf75.rules)
ou use a cópia deste repositório:

```sh
sudo install -m 644 data/udev/70-gf75.rules /etc/udev/rules.d/
sudo udevadm control --reload
```

Depois, desconecte e reconecte o cabo. Para remover:

```sh
sudo rm /etc/udev/rules.d/70-gf75.rules
sudo udevadm control --reload
```

> **Atenção:** o teclado usa a mesma interface para a iluminação e para parte das
> teclas. Com a regra instalada, programas executados pelo seu usuário podem ler a
> digitação enviada por esse canal.

## Desenvolvimento

O trabalho é organizado em [milestones](https://github.com/vinicgobbi/gf75/milestones)
e [issues](https://github.com/vinicgobbi/gf75/issues). Cada etapa tem uma branch
própria, integrada à `development` e depois à `main`.

## Licença

[GPL-3.0-or-later](LICENSE).

Projeto independente, sem vínculo com Epomaker ou Aula.
