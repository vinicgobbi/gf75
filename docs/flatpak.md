# Avaliação do Flatpak

O que o GF75 precisa acessar dentro do Flatpak, o que funciona sem permissão extra e o que
ainda falta testar ([#90](https://github.com/vinicgobbi/gf75/issues/90)). Este documento
não é o manifesto: ele é escrito à parte, pelo mantenedor
([#95](https://github.com/vinicgobbi/gf75/issues/95)).

## Como foi avaliado

Em 2026-12-31, com o Flatpak 1.18.6, o runtime `org.gnome.Platform` 51 e o
xdg-desktop-portal 1.22.2, no GNOME. As ferramentas de exemplo do `gf75-core` e comandos do
runtime rodaram no sandbox, sem um pacote instalado e sem enviar nada ao teclado. O pacote
de verdade é testado na [#97](https://github.com/vinicgobbi/gf75/issues/97).

## Acessos

| Uso no app | Sem permissão extra | O que é preciso |
|---|---|---|
| Detectar o teclado, em `/sys/class/hidraw` | Funciona | Nada |
| Abrir o teclado, em `/dev/hidraw*` | O nó não existe no sandbox | Acesso a todos os dispositivos (`--device=all`) e a regra udev no sistema |
| Cor do sistema, pelo portal | A leitura funciona | Nada |
| Som do computador | Não testado sem permissão | PipeWire hoje, PulseAudio depois da [#91](https://github.com/vinicgobbi/gf75/issues/91) |
| Mídia tocando, pelo MPRIS | Nenhum player aparece | Falar com os players no barramento de sessão (`org.mpris.MediaPlayer2.*`) |
| Aviso de suspensão, pelo logind | Sem acesso ao barramento do sistema | Evitar; veja [Suspensão](#suspensão) |
| Segundo plano e início automático | Usa o portal; não testado | Nada |
| Verificar atualizações | Desligada no Flatpak | Nada: o app não precisa de rede |

### Dispositivos

O Flatpak não tem uma permissão só para o `hidraw`, então é preciso liberar todos os
dispositivos. Isso não dispensa a regra udev: com a permissão e sem a regra, o nó aparece,
mas só o root pode abri-lo. O app distingue os dois casos
([#92](https://github.com/vinicgobbi/gf75/issues/92)).

O portal USB é a alternativa em estudo na
[#98](https://github.com/vinicgobbi/gf75/issues/98).

### Áudio

- **PipeWire:** a captura atual só funciona com o acesso a `xdg-run/pipewire-0`. Só com o
  socket do PulseAudio, ela falha ao iniciar.
- **PulseAudio:** com `--socket=pulseaudio`, o `parec` do runtime abriu o monitor da saída
  padrão e recebeu amostras. O servidor é o próprio PipeWire.
- **Diferença a tratar na #91:** pelo monitor do PulseAudio as amostras chegaram mesmo sem
  nada tocando. A captura atual pelo PipeWire é passiva e não recebe nada nesse caso.

### Suspensão

O logind só avisa pelo barramento do sistema, que o sandbox não alcança. Com permissão para
falar com `org.freedesktop.login1`, ele respondeu. Sem ela, o app continua funcionando, mas
não para a reação ao áudio antes de suspender.

A proposta é não pedir essa permissão: o teclado volta sozinho ao próprio efeito cerca de
2 s depois do último quadro. Falta confirmar no teclado que a reação retoma na volta. Se
falhar, a permissão é reavaliada na #97.

## Conexão com o app aberto

Confere se uma mudança feita depois de iniciar é percebida no sandbox. O comando só lê
`/sys`: não abre o teclado nem envia nada. Na pasta do projeto:

```sh
cargo build -p gf75-core --example conexao
flatpak run --filesystem="$PWD":ro --command="$PWD/target/debug/examples/conexao" \
  org.gnome.Platform//51
```

| Teste | Resultado |
|---|---|
| Teclado já no cabo ao iniciar | Detectado |
| Teclado conectado depois de iniciar | Detectado em até 2 s |
| Cabo desconectado e reconectado | As duas mudanças foram percebidas |
| Troca entre cabo e receptor, nos dois sentidos | Percebida em até 2 s |
| Troca entre cabo e Bluetooth, nos dois sentidos | Percebida em até 2 s |

Na troca pelo Bluetooth, a mesma ferramenta rodou ao mesmo tempo fora do Flatpak: as duas
mostraram as mesmas mudanças, com até 1 s de diferença. Não é preciso uma alternativa para o
sandbox.

Limites da detecção que valem também fora do Flatpak:

- A conexão é conferida a cada 2 s. Uma que dure menos pode não aparecer: em um dos testes, o
  Bluetooth voltou por cerca de 1 s, e nenhuma das duas o mostrou.
- Em uma das conexões, o teclado passou 11 s com o identificador `0000:0000` antes de receber o
  `3554:fa07`. Nesse intervalo, ele não é reconhecido.
