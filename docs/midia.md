# Detecção de mídia tocando

No modo por mídia, a reação ao áudio ([#22](https://github.com/vinicgobbi/gf75/issues/22))
só fica ativa enquanto há mídia tocando. Quem decide isso é o `MediaDetector`, no
módulo `media` do `gf75-core`. Ele é uma máquina de estados pura: recebe eventos e
o instante de cada um, sem relógio próprio e sem depender de GTK.

## Por que não basta o `PlaybackStatus`

Os players anunciam o estado pelo MPRIS, no barramento de sessão. Os navegadores,
porém, costumam continuar em `Playing` depois que a mídia parou: o vídeo foi pausado
na página, a aba foi fechada ou o anúncio terminou. Por isso `Playing` torna o player
apenas **candidato**, e a reprodução precisa de uma confirmação.

## Estados de cada player

| Estado | Quando |
|---|---|
| Parado | `Paused` ou `Stopped` |
| Candidato | Passou a `Playing`, ou voltou de uma suspensão |
| Tocando | Candidato com 0,5 s seguidos de áudio no monitor, ou com a `Position` andando |
| Suspenso | Ainda em `Playing`, mas com sinal de que nada toca (tabela abaixo) |

| Suspensão | Motivo | Retomada |
|---|---|---|
| Posição parada | A `Position` não andou em 3 leituras seguidas, cerca de 3 s | A `Position` volta a andar |
| Silêncio | Áudio abaixo de -50 dBFS pelo tempo configurado, 10 s por padrão | O som volta |
| Stream sumiu | O stream do app saiu do PipeWire, depois de ter sido visto | O stream volta |

Em qualquer suspensão, um `Seeked`, a troca de faixa (`Metadata`) ou um novo
`PlaybackStatus = Playing` também devolvem o player a candidato. O silêncio conta a
partir do último instante em que o player entrou em candidato ou em tocando, então
um player retomado tem o prazo inteiro de novo.

A mídia está tocando se algum player estiver tocando. Cada player é acompanhado
separadamente: um navegador travado não atrapalha o Spotify, e vice-versa.

### Casos tratados

- **Passagem silenciosa:** menos que o tempo de silêncio não interrompe a reação.
- **Player sem `Position`:** quando a leitura responde com erro, o player deixa de
  ser consultado e só o áudio decide. Ele nunca conta como parado pela posição.
- **Seek:** o `Seeked` atualiza a posição de referência, então pular para trás não
  conta como parada. Uma posição que volta sem `Seeked`, como numa troca de faixa,
  também não.
- **Navegador que extrapola a `Position`:** alguns navegadores continuam avançando a
  posição mesmo parados. A posição andando não tira um player da suspensão por
  silêncio; só o som de volta ou um evento do player tiram.

### Limitação aceita

Com um navegador travado em `Playing` e outro app sem MPRIS tocando, o áudio desse
outro app confirma o navegador por engano. O áudio do monitor é um só, de todos os
apps.

## Captura do áudio

O `MediaDetector::needs_audio` diz quando a captura precisa estar aberta: com algum
player candidato, tocando ou suspenso por silêncio. No silêncio a captura continua
aberta, para perceber a volta do som. Um player suspenso pela posição ou pelo stream
não mantém a captura aberta, e o ícone de microfone do GNOME some (veja
[audio.md](audio.md#indicador-de-microfone)). Quando a captura fecha, o detector
precisa ser avisado com `audio_stopped`.

## Monitor MPRIS

O `MprisMonitor` conecta ao barramento de sessão e entrega `MediaEvent`s por um
canal:

| Origem | Evento |
|---|---|
| Players já presentes ao iniciar, e `NameOwnerChanged` em `org.mpris.MediaPlayer2.*` | `Appeared` (com o PID do dono) e o `Status` atual, ou `Vanished` |
| `PropertiesChanged` de `org.mpris.MediaPlayer2.Player` | `Status` e `TrackChanged` |
| `Seeked` | `Seeked` |
| `read_position`, chamado a cada 1 s para os players de `position_wanted` | `Position` |

A `Position` só é lida enquanto algum player diz estar em `Playing`, inclusive os
suspensos, para perceber quando ela volta a andar. Cada consulta tem prazo de
500 ms, para que um player travado não segure quem pergunta.

Os sinais chegam numa thread própria (`gf75-mpris`), e as leituras da posição usam
outra conexão, na thread de quem chama. O monitor encerra a thread ao ser descartado.

O evento `Stream` já é tratado pelo detector, mas nada o produz ainda: acompanhar os
streams do PipeWire por PID fica para depois, se o silêncio e a posição não bastarem.

## Como validar

A ferramenta `midia` não abre o teclado. Ela acompanha os players, abre e fecha a
captura como o modo por mídia fará e mostra cada evento e conclusão, também
gravados no relatório:

```sh
cargo run -p gf75-core --example midia -- backups/midia.txt 180
```

Roteiro sugerido, com o navegador:

1. Tocar um vídeo: o estado deve ir a `TOCANDO` em menos de 1 s.
2. Pausar pelo botão da página: `PARADO`, pelo `Paused` ou, se o navegador continuar
   em `Playing`, por posição parada em ~3 s ou por silêncio em 10 s.
3. Voltar a tocar: `TOCANDO` de novo.
4. Pular para outro trecho: o estado continua `TOCANDO`.
5. Fechar a aba tocando: o player sai, e o estado vai a `PARADO`.
6. Tocar música em outro player junto com o navegador: cada um com seu estado.
