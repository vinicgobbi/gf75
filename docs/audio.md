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
| Pulso | RMS em relação ao som recente: 1 no nível das partes mais altas, 0 a 12 dB abaixo delas |
| Espectro | 16 faixas de 40 Hz a 16 kHz, espaçadas por igual na escala logarítmica, em relação à faixa mais forte do som recente: 1 nela, 0 a 30 dB abaixo dela |
| Silêncio | RMS abaixo de -50 dBFS, para o detector de reprodução ([#41](https://github.com/vinicgobbi/gf75/issues/41)), ou 200 ms sem amostras novas |

A intensidade e as bandas vão de 0, em -60 dBFS ou menos, a 1, em 0 dBFS. Elas
sobem em ~20 ms, para acompanhar as batidas, e descem em ~250 ms, para não piscar.

Música costuma ficar entre -20 e -10 dBFS, o que dá uma intensidade quase sempre
entre 0,7 e 0,85: usada direto no brilho, o teclado fica quase sempre no máximo.
Por isso o brilho segue o pulso. A referência do pulso sobe em ~100 ms quando o
som fica mais alto e desce em ~4 s quando ele fica mais baixo, então o pulso varia
com as batidas em qualquer volume e se ajusta a uma parte mais calma da música.
No silêncio, o pulso fica em 0 e a referência não muda.

O espectro segue a mesma ideia, como o ajuste automático de sensibilidade do cava:
uma referência só, a da faixa mais forte, com os mesmos tempos da do pulso. Por
ser uma referência para todas as faixas, o formato do som se mantém: com graves
fortes, as barras da esquerda ficam mais altas. As faixas mais graves são mais
estreitas que a resolução da FFT (~23 Hz) e usam pelo menos uma frequência dela.

Quando nada toca, o PipeWire para de entregar amostras à captura. Sem o limite de
200 ms, a janela ficaria com o fim do último som, e os níveis ficariam parados
nele, como se o som continuasse. Com som, os pacotes chegam a cada ~20 ms.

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

A ferramenta mostra a taxa negociada, a intensidade, o pulso, as bandas, o espectro e o
silêncio, e termina com o tempo de CPU do processo, lido de `/proc/self/stat`.

## Quadros da reação

O `Reaction`, no módulo `reaction`, transforma os níveis em um `ReactionFrame`: cor
e brilho de cada tecla, na ordem do layout. O mesmo quadro vira o `DirectFrame`
enviado ao teclado, pelo campo `led` de cada tecla (veja [layout.md](layout.md)), e
o `Frame` da prévia. Por isso a prévia mostra exatamente o que o teclado mostra.

| Fonte de cor | Cor das teclas |
|---|---|
| Sistema | A cor de destaque, que o app lê pelo portal e passa com `set_accent`. Se ela sumir, vale a última. Se o ambiente nunca a forneceu, vale a reserva (`fallback`): a cor já escolhida pelo usuário ou, sem ela, o azul da paleta. Veja [accent-color.md](accent-color.md) |
| Definida | Uma cor escolhida pelo usuário |
| Multicolorido | O multicolorido do teclado: arco-íris da esquerda para a direita, começando no vermelho, pelo centro de cada tecla na largura da caixa. É o mesmo da prévia da iluminação |
| Várias cores | Gradiente com as cores igualmente espaçadas, da tecla mais à esquerda à mais à direita, pelo centro de cada tecla no layout. Com uma só cor, todas as teclas a usam; sem nenhuma, vale a do sistema ou a reserva dela |

O brilho percebido de cada tecla vem do efeito. Ele é elevado ao quadrado antes de
ir ao teclado, porque o olho percebe o brilho do LED de forma não linear: sem isso,
as variações perto do máximo quase não aparecem. O brilho é aplicado às cores do
`DirectFrame`; na prévia, ele vai no `level` de cada LED.

### Efeitos

O `ReactionEffect` escolhe como as teclas reagem ([#45](https://github.com/vinicgobbi/gf75/issues/45)).
A fonte de cor vale para todos. Para as barras e as ondas, as teclas ficam em
fileiras contadas de baixo, pelo centro vertical no layout: no F75, 0 é a fileira
do espaço e 5 a das teclas F.

| Efeito | Chave | Como reage |
|---|---|---|
| Pulso | `pulse` | O teclado todo segue o pulso, com brilho percebido de 0,4 a 1 |
| Espectro | `spectrum` | Cada tecla mostra a faixa do espectro da sua posição horizontal, com os graves à esquerda. A barra sobe de baixo para cima, e a tecla do topo acende em parte, para a subida ficar suave |
| Centro | `center` | O espectro espelhado: graves no meio e agudos nas duas bordas |
| Medidor | `meter` | Uma barra, da altura do pulso, que sobe no teclado todo |
| Ondas | `waves` | Uma batida é uma subida do pulso de mais de 0,2 acima da média dos últimos ~300 ms, com pelo menos 150 ms entre duas. Cada batida solta uma onda de ~1,2 fileira, que sobe a 9 fileiras por segundo, perde força até passar da de cima e some. Até 6 ondas ao mesmo tempo |
| Faíscas | `sparks` | As 6 faixas mais agudas soltam até 45 faíscas por segundo, com a taxa crescendo com o quadrado delas. Cada faísca acende uma tecla ao acaso, que cai a ~37% em 300 ms |

Fora do pulso, as teclas apagadas ficam com brilho percebido de 0,2, para as barras,
ondas e faíscas aparecerem sem o teclado parecer desligado. As ondas e faíscas
avançam pelo tempo entre os quadros, então andam igual em qualquer FPS. Trocar de
efeito, ou a reação parar, apaga as que estavam no teclado.

Em silêncio, o espectro, o centro e o medidor descem na hora, e as ondas e faíscas
terminam de sumir. Depois disso, todos os efeitos ficam em um quadro fixo, que não
muda com o ruído: o pulso no piso de 0,4 (0,16 no LED), os outros no de 0,2. Assim
o teclado não pisca, e o modo direto só reenvia o quadro parado a cada 500 ms.

## Modos de ativação

O `ReactionEngine` junta a captura, a análise, a detecção de mídia
([midia.md](midia.md)) e os quadros. A `ReactionPolicy` decide o que fica ativo:

| Modo | Quadros | Captura | MPRIS |
|---|---|---|---|
| Desligada | Nunca | Fechada | Fechado |
| Sempre ativo | O tempo todo | Aberta | Fechado |
| Por mídia | Só com mídia tocando | Enquanto o detector pede (`needs_audio`) | Aberto |

Em qualquer modo, sem o cabo USB ou durante a suspensão nada fica aberto e nenhum
quadro é enviado.

### Devolver o efeito nativo

O modo direto é volátil: cerca de 2 s depois do último quadro, o teclado volta
sozinho ao efeito nativo ([protocolo.md](protocolo.md#modo-direto)). Por isso
devolver o efeito é só parar de enviar:

- **Ao fechar o app**, ou se ele travar, os quadros param.
- **Ao suspender**, o `PrepareForSleep(true)` do logind para os quadros e fecha a
  captura. Não é preciso atrasar a suspensão: se o teclado continuar ligado, ele
  volta sozinho; se for desligado, inicia no efeito nativo. Com o
  `PrepareForSleep(false)`, a reação retoma.
- **Ao desconectar o cabo**, não há para onde enviar. Ao reconectar, o teclado é
  lido de novo e a reação retoma em seguida.

### Envio e gravações

Os quadros saem pela thread do worker, a mesma das leituras e gravações, para que
um quadro nunca se misture com uma leitura do teclado. Com a reação ativa:

- uma gravação pedida enquanto os quadros são enviados é recusada com aviso;
- uma gravação pedida nos 3 s depois do último quadro espera o teclado soltar os
  LEDs e então é aplicada;
- o estado do teclado só é lido quando o modo direto não está segurando os LEDs.
  Ao conectar o cabo, a leitura vem antes do primeiro quadro.

### Cor de destaque

Com a reação ligada (sempre ativo ou por mídia), a sincronização com a cor de
destaque não grava a paleta: a cor vai só para o `Reaction`, como a fonte de cor
"sistema". Ao desligar a reação, a sincronização volta a gravar, se estiver ligada.

### Validação

Conferido em 2026-12-22 no teclado de referência, pelo cabo, com o app em
desenvolvimento:

| Situação | Resultado |
|---|---|
| Sempre ativo | O teclado reagiu ao som, e o ícone de microfone apareceu |
| Cor de destaque trocada nas Configurações | A cor da reação mudou, sem gravar a paleta |
| Cor definida e gradiente | As teclas seguiram a cor e o gradiente da esquerda para a direita |
| Cabo desconectado e reconectado | A reação retomou sozinha |
| Suspensão e retorno | A reação retomou sozinha |
| Por mídia | Só reagiu com mídia tocando e voltou ao efeito nativo ao pausar |
| App fechado | O efeito nativo voltou em cerca de 2 s |

Na [#44](https://github.com/vinicgobbi/gf75/issues/44), com os efeitos da #45:

| Situação | Resultado |
|---|---|
| Digitação longa com a reação sempre ativa e música tocando | Nenhuma tecla perdida ou repetida |
| Player falso em `Playing`, com a posição parada | A reação parou em cerca de 3 s |
| Player falso em `Playing`, com a posição andando e sem som | A reação parou depois de 10 s de silêncio |
| Outro app tocando com o player falso ainda em `Playing` | A reação voltou |
| Suspensão e retorno, com Ondas ou Espectro | A reação retomou sozinha |
| Cabo desconectado e reconectado, com Ondas ou Espectro | A reação retomou sozinha |

O player falso é um serviço MPRIS que fica em `Playing` sem tocar nada, como um
navegador travado.

### Escolhas guardadas

As escolhas ficam na aba "Reação ao áudio" da janela e valem na hora, sem o botão
"Aplicar": nada é gravado no teclado. A aba mostra a prévia com a reação em tempo
real, o aviso de que ela só funciona pelo cabo USB e, com a reação ligada, o aviso
do ícone de microfone. A cor é escolhida como na aba da iluminação, com as mesmas
10 cores predefinidas e o multicolorido ([#46](https://github.com/vinicgobbi/gf75/issues/46)):
escolher uma cor da grade, o multicolorido, outra cor ou várias cores desliga a cor
do sistema, e desligar a cor do sistema volta à última cor escolhida. Enquanto a
reação envia quadros, uma faixa avisa que ela está com os LEDs, e o "Aplicar" da
iluminação fica desativado.

| Controle | Chave | Valores |
|---|---|---|
| Reagir ao áudio | `audio-reaction` | `off` (padrão), `always` ou `media` |
| Efeito | `audio-effect` | `pulse` (padrão), `spectrum`, `center`, `meter`, `waves` ou `sparks` |
| Silêncio para parar, só com mídia | `audio-silence-timeout` | De 1 a 120 s (padrão 10) |
| Usar cor do sistema, a grade, Outra cor e Várias cores | `audio-color-source` | `system` (padrão), `custom`, `multicolor` ou `colors` |
| Uma cor da grade ou Outra cor | `audio-color` | Cor da fonte `custom`, como `'#ff0000'` |
| Cor 1, Cor 2… | `audio-colors` | De 2 a 8 cores do gradiente, como `"['#ff0000', '#0000ff']"` |

Mudanças feitas por fora, pelo `gsettings`, também aparecem na aba e valem na hora.
Em desenvolvimento, o app usa o esquema compilado no build; para o `gsettings`
enxergá-lo, aponte para a pasta dele com `GSETTINGS_SCHEMA_DIR`.
