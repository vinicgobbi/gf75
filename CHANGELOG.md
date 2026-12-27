## v0.8.1 (2026-12-27)

### Correções

- **gtk**: sincroniza a cor do sistema com a reação parada

## v0.8.0 (2026-12-26)

### Novidades

- **gtk**: avisa quando um link não abre
- **gtk**: traduz com gettext e define teclas de acesso
- **gtk**: anuncia ao leitor de tela que os ajustes foram aplicados
- **gtk**: adiciona ações e atalho para aplicar e descartar

### Correções

- **gtk**: corrige as legendas cortadas na prévia
- **gtk**: diz a cor escolhida e a versão dos botões no leitor de tela
- **gtk**: anuncia as faixas ao leitor de tela
- **gtk**: corrige a porcentagem das escalas no leitor de tela
- **gtk**: evita cortar a barra de título em janelas estreitas
- **gtk**: dá título ao grupo de segundo plano nas preferências
- **gtk**: revisa os textos conforme o guia da interface
- **gtk**: corrige o foco e o estado dos controles
- **gtk**: descreve a prévia com o nome da cor
- **gtk**: reorganiza o menu principal e o encerramento
- **gtk**: desenha a prévia com as cores do tema
- **gtk**: adapta a janela estreita ao texto ampliado
- **gtk**: simplifica os avisos e as mensagens de erro

### Desempenho

- **gtk**: lê e grava arquivos fora da thread principal

### Melhorias internas

- **gtk**: mostra os detalhes do teclado em um AdwDialog
- **gtk**: liga as preferências diretas com settings.bind
- **gtk**: migra a janela para um template
- **gtk**: migra as abas para templates
- **gtk**: unifica a seção de cores das duas abas
- **gtk**: migra os diálogos e os atalhos para templates
- **gtk**: move os testes da janela para arquivo próprio
- **gtk**: renomeia os módulos conforme o guia da interface

## v0.7.0 (2026-12-26)

### Novidades

- **gtk**: avisa das versões novas e mostra o que mudou em cada uma
- **core**: identifica o canal de instalação
- **core**: compara as versões e monta o changelog acumulado
- **gtk**: avisa quando a cor do sistema deixa de ser fornecida
- aplica a disponibilidade da cor do sistema à reação ao áudio
- **gtk**: mostra por que a cor do sistema está indisponível
- **core**: acompanha a cor do sistema e o portal em tempo real
- **core**: classifica a disponibilidade da cor do sistema

### Correções

- **core**: descarta a cor do sistema pendente quando ela some

## v0.6.0 (2026-12-23)

### Novidades

- **gtk**: usa os nomes oficiais dos efeitos
- **gtk**: mostra os estados do teclado nos detalhes
- **core**: lê o sistema, a trava da tecla Win e o modo do knob
- **core**: adiciona a ferramenta que compara os estados do teclado
- **gtk**: mostra como restaurar o teclado com Fn + Esc
- **gtk**: mostra os detalhes do teclado e os recursos indisponíveis
- **core**: descarta do rascunho os efeitos que o teclado não aceita
- **gtk**: não inicia a reação ao áudio em revisões não testadas
- **core**: limita revisões não testadas do teclado aos recursos básicos
- **core**: valida a assinatura do F75 antes de abrir o teclado
- **core**: coleta a identidade USB do teclado pelo sysfs

### Correções

- **core**: confere o modo do knob pelo giro, e não por uma luz

## v0.5.0 (2026-12-23)

### Novidades

- **gtk**: escolhe a cor da reação como na iluminação
- **core**: adiciona o multicolorido às fontes de cor da reação
- **gtk**: adiciona a escolha do efeito da reação ao áudio
- **core**: adiciona efeitos à reação ao áudio
- **core**: adiciona o espectro em faixas à análise
- **gtk**: adiciona a aba da reação ao áudio
- **gtk**: envia os quadros da reação ao áudio pelo worker
- **core**: adiciona a política e o motor da reação ao áudio
- **core**: monta os quadros da reação a partir das fontes de cor
- **core**: adiciona o detector de mídia tocando pelo MPRIS
- **core**: adiciona captura e análise do áudio de saída
- **core**: adiciona o mapa de LEDs do F75 ao layout
- **core**: libera o envio do modo direto com ritmo controlado
- **core**: adiciona o envio bloqueado de quadros do modo direto

### Correções

- **build**: inclui a licença do cookie-factory nos pacotes
- **core**: trata a falta de amostras como silêncio na análise
- **core**: faz o brilho da reação variar com a música

## v0.4.0 (2026-12-22)

### Novidades

- **interface**: mantém a prévia e os controles sem o teclado
- **interface**: guarda o último estado lido do teclado
- **core**: mostra o último estado conhecido sem o teclado
- **interface**: adiciona Descartar e o aviso de ajustes pendentes
- **interface**: adiciona o widget de prévia do teclado
- **core**: calcula a prévia de cada tecla a partir do estado em edição
- **core**: descreve o layout do F75 em arquivo de dados

### Correções

- **gtk**: encurta o aviso de teclado desconectado
- **gtk**: melhora a leitura da prévia
- **core**: ajusta a fileira de baixo do layout do F75

## v0.3.0 (2026-12-22)

### Novidades

- **gtk**: adequa a interface às diretrizes do GNOME

### Correções

- **gtk**: corrige o início automático quando o app muda de lugar

## v0.2.1 (2026-12-21)

### Correções

- **gtk**: impede o encerramento durante uma gravação
- **gtk**: encerra o app sem esperar uma leitura do teclado

## v0.2.0 (2026-12-21)

### Novidades

- permite escolher os efeitos nativos do teclado
- **core**: libera a cor livre nos efeitos validados
- **core**: libera os 14 efeitos validados no teclado
- **core**: prepara a seleção dos efeitos nativos

### Correções

- mostra o nome do app como GF75

## v0.1.0 (2026-12-21)

### Novidades

- **gtk**: adiciona a interface em inglês
- **gtk**: adiciona a janela Sobre e termina a gravação ao encerrar
- adiciona ícone, atalho, metainfo e instalação
- **gtk**: permite iniciar com a sessão sem abrir a janela
- **gtk**: permite continuar em segundo plano com a janela fechada
- **gtk**: acompanha a troca da cor de destaque do sistema
- **gtk**: lê a cor de destaque do sistema pelo portal
- **gtk**: guarda as preferências com GSettings
- **core**: informa a cor guardada na posição da cor livre
- **gtk**: adiciona controles de cor, brilho e liga/desliga
- **core**: aplica vários ajustes de iluminação de uma vez
- **gtk**: adiciona janela principal e estados de conexão
- **core**: adiciona cor, brilho e liga/desliga
- **core**: adiciona regra udev e erro de permissão
- **core**: detecta o teclado e o modo de conexão
- **core**: permite desligar as releituras na validação
- **core**: adiciona gravação restrita e ferramenta de validação
- **core**: adiciona ferramenta de diagnóstico com backup
- **core**: adiciona leitura do estado da iluminação

### Correções

- **gtk**: espera a animação terminar antes de capturar as telas
- **gtk**: mantém os LEDs apagados ao aplicar uma cor com a iluminação desligada
- **core**: reconhece o F75 no Bluetooth 5.0
- **core**: espaça as mensagens e relê respostas malformadas
- **core**: exibe brilho e cor do efeito ativo
- **core**: exibe a cor fixa do índice ativo
