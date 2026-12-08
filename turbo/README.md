# Omega Turbo

Quadros a mais em qualquer jogo e em qualquer placa de vídeo, sem injetar nada no jogo e sem atrasar os comandos.

## As duas regras e como cada uma é cumprida

### 1. Sem atraso nos comandos
A geração de quadros comum **interpola**: espera o próximo quadro real para criar o do meio, e por isso atrasa tudo em
meio quadro ou mais. O Turbo nunca espera um quadro futuro. Ele faz duas coisas:

- **Reprojeção pelo mouse.** O Turbo lê o mouse do mesmo jeito que o jogo lê (Raw Input, só leitura). Um instante antes de
  cada atualização da tela, ele gira o último quadro real até onde a câmera já estaria com o movimento mais recente.
  Uma rotação pura da câmera move a imagem por uma transformação exata (homografia), que não depende da profundidade
  da cena. Assim, a mira responde **mais rápido do que no próprio jogo**: é a ideia do Reflex 2 Frame Warp da NVIDIA
  e do timewarp da realidade virtual, só que para qualquer jogo e qualquer placa.
- **Extrapolação do resto.** O movimento que não vem do mouse (andar, objetos) é previsto pelo fluxo óptico dos dois
  últimos quadros reais, para frente e nunca para trás.

Cada quadro real novo vai para a tela assim que chega e passa na frente de qualquer quadro gerado que esteja na fila.
O caminho da captura custa um tempo, e o **M0 mede quanto**. Esse tempo pode ser compensado de três formas:

1. **Limite de base.** Em jogos presos na placa de vídeo, o Turbo segura o jogo um pouco abaixo do máximo pelo limitador
   do driver. Isso esvazia a fila de renderização e economiza 1 a 2 quadros de atraso, mais do que a captura custa.
2. **Apresentação no último instante.** Cada quadro sai alinhado à atualização da tela, com fila de no máximo 1.
3. **Intercalação, se a medição mostrar que é preciso.** Os quadros reais aparecem direto do jogo, e o Turbo só desenha
   nos intervalos entre eles.

### 2. Não exige janela nem tela cheia sem bordas
No Windows 10 e 11, um jogo DirectX 9 a 12 em "tela cheia" já roda por baixo como uma janela sem bordas com modelo flip
(Otimizações de Tela Cheia), e o DirectX 12 nem tem tela cheia exclusiva de verdade. Por isso a captura (Windows.Graphics.Capture)
e uma camada por cima continuam funcionando com o jogo em tela cheia. Durante o Turbo, e sempre com reversão, o Omega:

- tira a marca "desativar otimizações de tela cheia" do executável, se existir;
- liga as "otimizações para jogos em janela" do Windows 11 para o executável, levando DirectX 10 e 11 antigos para o modelo flip;
- em jogos OpenGL e Vulkan com placa NVIDIA, usa o ajuste do driver "apresentar pela cadeia DXGI".

A camada do Turbo não recebe foco nem cliques (o jogo continua em primeiro plano) e fica fora das capturas de tela, para
o Turbo não capturar a si mesmo.

## Etapas
- **M0** (feito): capturar um jogo, mostrá-lo numa camada por cima e medir o atraso de cada etapa. Inclui um
  alvo de teste (`--testgame`) que roda em janela ou em tela cheia exclusiva.
- **M1** (feito): reprojeção pelo mouse com calibração automática (o Turbo cruza os movimentos do mouse com o deslocamento medido
  na imagem e descobre sozinho a sensibilidade e o campo de visão; se o mouse move um cursor em vez da câmera, a reprojeção desliga).
- **M2** (feito, sem o fluxo óptico): extrapolação por fluxo óptico, máscara automática da interface do jogo (o que fica parado enquanto a câmera gira
  não é deformado) e preenchimento das bordas reveladas.
- **M3**: limite de base pelo driver, ampliação de resolução (FSR 1, MIT) para PCs fracos, um botão Turbo por jogo no
  painel, e o perito medindo FPS real e FPS mostrado separadamente.

## Medido no M0 (08/12/2026, RTX 4060 Ti, tela de 240 Hz, alvo de teste a 40 q/s)
| | Em janela | Tela cheia exclusiva |
|---|---|---|
| Quadros capturados | 400 de 400 | 321 de 321 |
| Do jogo apresentar até o Turbo ter o quadro (selo nos pixels) | 3,0 ms (p95 5,7) | 3,7 ms (p95 6,4) |
| Trabalho do Turbo por quadro (cópia e apresentação) | 0,07 ms | 0,07 ms |
| Atraso somado até a tela | 1 atualização (4,17 ms) | 1 atualização (4,17 ms) |
| O jogo saiu da tela cheia ou ficou "tapado" | — | nunca (0 de 480 quadros) |

Duas armadilhas foram achadas nas medições e corrigidas:

- **Captura limitada a 60 Hz.** Por padrão, o Windows 11 só entrega a captura a cada ~16,7 ms, o que dava 13 ms de atraso e
  quadros irregulares. Agora o Turbo pede intervalo mínimo de 1 ms.
- **Mover a camada travava a captura.** Mover a camada pela thread de captura esperava a thread da janela e custava ~9 ms
  por quadro. Agora só move quando o jogo muda de lugar, e sem esperar.

O atraso somado de 1 atualização vale quando o jogo já era composto pelo DWM. Um jogo em tela cheia que estava em flip
independente sem o Turbo perde mais 1 atualização: até 8,3 ms a 240 Hz, ou 33 ms a 60 Hz. É esse custo que o M1
(reprojeção pelo mouse) e a intercalação precisam superar. Falta medir num jogo de verdade, inclusive DirectX 9,
OpenGL e jogos com anti-cheat.

## Medido no M1 (08/12/2026, mesma máquina, alvo de teste a 30 q/s com a câmera guiada pelo mouse simulado)
O mouse simulado é o mesmo movimento, calculado pelo relógio, no alvo e no Turbo. Assim dá para saber, a cada atualização
da tela, quanto a câmera mostrada está atrás do mouse naquele instante ("idade da câmera").

| | Idade da câmera (mediana) | p95 | Quadros na tela |
|---|---|---|---|
| Jogo sozinho, composto pelo Windows | 24,8 ms | 41,4 ms | 30/s |
| Jogo sozinho, flip independente (melhor caso nativo) | 20,6 ms | 37,3 ms | 30/s |
| Turbo sem reprojeção (`--no-warp`) | 24,8 ms | 45,2 ms | 240/s |
| **Turbo com reprojeção** | **5,1 ms** | **13,9 ms** | **240/s** |
| Turbo com previsão do mouse (`--predict 1`, experimental) | 0,1 ms | 24,0 ms | 240/s |

- **Calibração automática:** o Turbo descobriu sozinho, só pelas imagens, −0,2498 px por contagem (o valor verdadeiro era
  −0,2500) e o atraso do jogo, com confiança 1,000. O teste de unidade confirma que num jogo de cursor a confiança fica
  baixa e a reprojeção não liga.
- **Pontualidade:** 1 quadro entregue tarde em 2.638.
- **Previsão do mouse:** zera a mediana, mas erra nas mudanças bruscas de direção (p95 de 24 ms neste movimento
  simulado, que é mais agressivo que uma mão). Fica desligada até ser medida com um mouse de verdade.
- **Ainda não feito:**
  - As bordas reveladas pela virada repetem o pixel da beirada.
  - A interface do jogo (mira, placar) se move junto com a imagem.
  - O deslocamento é plano, sem a rotação exata.
  - Tudo isso é o M2, e nada foi testado num jogo de verdade nem com um mouse físico.

## Medido no M2 (08/12/2026, alvo de teste com câmera 3D de 90°, mira e barra de vida, 30 q/s, mouse simulado)
O M2 troca o deslocamento plano pela rotação de câmera de verdade e aprende sozinho:

- o campo de visão do jogo: as bordas andam mais que o centro numa virada, numa proporção que depende só dele;
- a interface do jogo: os pixels que ficam parados enquanto a câmera gira (mira, vida, placar) não são movidos;
- as bordas: a faixa revelada pela virada é preenchida com um borrão da beirada.

Médias de 2 rodadas:

| | Resultado |
|---|---|
| Campo de visão descoberto | 89,4° e 93,4° (verdadeiro 90°) |
| Sensibilidade descoberta | −0,2551 e −0,2440 px/contagem (verdadeira −0,2496), confiança 0,98–1,00 |
| Idade da câmera, jogo sozinho (composto / flip independente) | 24–28 ms / 20–24 ms (p95 ~40 / ~36 ms) |
| **Idade da câmera com o Turbo** | **4,6–4,7 ms (p95 17–20 ms)** |
| Erro perto das bordas, deslocamento plano (M1) | 38 px (p95 137–140 px) |
| **Erro perto das bordas, rotação (M2)** | **13–16 px (p95 53–58 px)** |
| Mira parada durante as viradas, com a máscara | 156/171 e 171/184 verificações (91–93%) |
| Mira parada durante as viradas, sem a máscara (`--no-hud`) | 0 de 187 |
| Quadros entregues tarde | 1 em 6.226 |

O que as medições ensinaram:

- **A própria mira do jogo puxava a calibração para zero.** O movimento agora é medido numa faixa a 35% da altura, longe da mira.
- **Em viradas rápidas a imagem anda mais de 100 px por quadro real.** O movimento passou a ser medido por busca de molde
  na faixa inteira.
- **O campo de visão só sai certo dos movimentos pequenos.** Nos grandes, as laterais saem da faixa.

O movimento simulado chega a 8 rad/s (475°/s), bem acima de uma mão, e é dele que vêm os p95 altos.

**Ainda não testado:**
- o giro vertical (pitch), que está escrito mas o alvo de teste só gira na horizontal;
- um jogo de verdade com mouse físico;
- a qualidade visual das bordas preenchidas.

A camada fica fora das capturas de tela, então só dá para ver ao vivo.

## Uso
```
omega-turbo --list                         janelas visíveis, para escolher o alvo
omega-turbo --testgame [--sim] [--fps 40] [--fullscreen] [--secs 15]
omega-turbo --pass <parte do título> [--sim] [--no-warp] [--predict 0..1] [--margin ms] [--secs 20]
```

## Correções depois do primeiro teste no Valorant (08/12/2026)
No Valorant (125–225 q/s numa tela de 240 Hz), o Turbo nunca aprendeu o mouse: a confiança chegou no máximo a 0,89. A camada
ficou o tempo todo por cima só repetindo os quadros, o que somava uma atualização de atraso. Corrigido:

- **A camada só aparece quando ajuda:** com a reprojeção aprendida e o jogo abaixo de 85% da taxa da tela. Fora disso fica
  escondida e o jogo aparece direto, sem nada somado. Ela troca de estado no máximo uma vez por segundo.
- **Aprendizado robusto:** usa os últimos 20 s de movimento (até 600 pares), não 1 s. Descarta os pares que se afastam mais
  de 3× do erro típico (andar, outros jogadores, efeitos), refina o atraso só com os pares que ficaram e repete.
  O teste com um terço dos pares "sujos" acerta atraso e sensibilidade. O campo de visão sai da mediana, não da média.
- **Alvo de teste a 30 q/s:** ativo em 85% do tempo (os 15% restantes foram aprendendo). Idade da câmera 5,0 ms (p95 8,8 ms),
  contra 23,6 ms do jogo sozinho. Erro nas bordas com p95 de 37 px.
- **Alvo de teste a 230 q/s:** camada escondida 98% do tempo, "o jogo já está rápido".

## M3, primeira parte (08/12/2026): memória por jogo, início automático e ampliação
- **Início automático.** O dock (`agent_win.rs`, `turbo_for_front`) inicia `omega-turbo.exe --hwnd <janela> --auto` quando um
  jogo de verdade vem para a frente, uma vez por janela de jogo. O Turbo roda até o jogo fechar e grava as linhas em
  `~/.omega/turbo/last.txt`. Ele mesmo decide se roda, pelo painel:
  - "Omega Turbo" desligado: não roda;
  - "Jogos sem o Turbo": não roda nesses jogos;
  - jogos com anti-cheat (`game::ANTICHEAT`): só se estiverem em "Liberar em jogos com anti-cheat".

  Desligar no painel para o Turbo em até 2 s. Vai junto com o dock: instalador, CI e desinstalador.
- **Memória por jogo.** O que foi aprendido (atraso, sensibilidade, campo de visão, proporcionais à largura) fica em
  `~/.omega/turbo/games.json` e é usado já no primeiro segundo da sessão seguinte. Testado: sem memória, ~2 s aprendendo;
  com memória, ativo no primeiro segundo.
- **Checagem ao vivo** (`calib::check`): a cada 5 quadros reais, o Turbo confere se a imagem do último 1,5 s seguiu o mouse
  do jeito aprendido. Se não seguiu, ele some na hora. Isso cobre menu de compras, mapa, cursor e uma sensibilidade
  lembrada que mudou.
- **Mais travas.** A camada também some com outra janela na frente (Alt+Tab) e com o cursor do mouse aparecendo sobre o
  jogo. Escondido, o Turbo não desenha nada; só confere o estado a cada 15 ms.
- **Ampliação** (painel → "Ampliação para PCs fracos", ou `--upscale`): com o jogo numa janela menor que a tela, a camada
  cobre o monitor inteiro e amplia com Catmull-Rom e uma nitidez que recua nas bordas fortes, no espírito do FSR 1.
  O giro e a máscara da interface trabalham nos pixels do jogo. Testado: 960×540 mostrado em 1920×1080 (2×), 240 q/s,
  mira 5,3 ms atrás do mouse. O quadro salvo pelo próprio Turbo (`OMEGA_TURBO_DUMP`) mostra bordas nítidas e a mira parada.
- **Limites:**
  - Em tela cheia exclusiva numa resolução menor, quem amplia é o Windows ou o monitor, antes da captura: a ampliação do
    Turbo só funciona com o jogo em janela.
  - Restam pequenos rastros onde a imagem girada passa pela interface (uma cópia fraca da barra de vida, 2 px da mira).
  - O início pelo dock não foi exercitado de ponta a ponta. Testado: o modo `--hwnd --auto`, que é o que o dock chama.
