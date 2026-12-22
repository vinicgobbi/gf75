# Captura e análise do áudio

A reação ao áudio ([#22](https://github.com/vinicgobbi/gf75/issues/22)) lê o som
que sai do computador e o transforma em níveis de 0 a 1. Tudo fica no `gf75-core`,
no módulo `audio`, sem depender de GTK.

## Captura

O `Capture` abre um stream de captura no PipeWire com `stream.capture.sink`. O
stream não escolhe um dispositivo: o gerenciador de sessão o liga ao monitor da
saída padrão e o move quando ela muda.

| Propriedade | Valor | Motivo |
|---|---|---|
| `stream.capture.sink` | `true` | Captura o que sai pela saída, e não o microfone |
| `node.passive` | `true` | Não mantém a saída ativa; sem som tocando, nada chega |
| `node.latency` | `1024/48000` | Uma entrega a cada ~21 ms, o suficiente para 20 quadros por segundo |
| Formato | `F32LE`, taxa e canais da saída | Os canais são misturados em um só |

As amostras ficam num buffer de no máximo 48 000 posições, cerca de 1 s a 48 kHz.
Se ninguém as ler, as mais antigas são descartadas. Descartar o `Capture`
desconecta o stream, então a captura só existe enquanto a reação precisar dela.

Conferido em 2026-12-22 com a ferramenta `audio`: ao trocar a saída de som com
música tocando, os níveis continuaram acompanhando o áudio na saída nova.

### Indicador de microfone

Enquanto a captura está aberta, o GNOME mostra o ícone de microfone em uso. O
indicador do GNOME Shell aparece para qualquer stream de gravação, e o stream do
GF75 é um deles (`Stream/Input/Audio`), mesmo capturando só a saída. O microfone
não é usado.

O GF75 não esconde o stream do indicador. Em vez disso:

- no modo por mídia, a captura só fica aberta enquanto há mídia tocando;
- no modo sempre ativo, ela fica aberta o tempo todo, e o ícone também;
- a interface avisa sobre o ícone ao ativar a reação.

## Análise

O `Analyzer` recebe as amostras pela trait `AudioSource`, que nos testes é
substituída por amostras sintéticas. A cada chamada, ele analisa as últimas 2048
amostras, cerca de 43 ms a 48 kHz.

| Nível | Como é calculado |
|---|---|
| Intensidade | RMS da janela, em dBFS. Um seno no volume máximo vale 1 |
| Graves | Potência de 20 a 250 Hz, pela FFT com janela de Hann |
| Médios | De 250 a 4000 Hz |
| Agudos | De 4000 a 16000 Hz |
| Silêncio | RMS abaixo de -50 dBFS, para o detector de reprodução ([#41](https://github.com/vinicgobbi/gf75/issues/41)) |

Os níveis vão de 0, em -60 dBFS ou menos, a 1, em 0 dBFS. Eles sobem em ~20 ms,
para acompanhar as batidas, e descem em ~250 ms, para não piscar.

## Consumo de CPU

Medido em 2026-12-22 com a ferramenta `audio`, no build de release, em um Intel
Core i5-10210U, com o navegador tocando música:

| Situação | CPU |
|---|---|
| Captura e análise a 15 por segundo, por 20 s | 0,07 s, ou 0,3% de um núcleo |

Para repetir, sem abrir o teclado:

```sh
cargo run --release -p gf75-core --example audio -- 20
```

A ferramenta mostra a taxa negociada, a intensidade, as bandas e o silêncio, e
termina com o tempo de CPU do processo, lido de `/proc/self/stat`.
