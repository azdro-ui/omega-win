# Omega Turbo: revisão de engenharia e proposta (11/12/2026)

Revisão do código atual (`turbo/src`, 1.452 linhas) e do que as sessões reais mostraram. Termina numa proposta, o
**Turbo 2**, com prioridades, ganho esperado e como medir cada passo.

## 1. Onde ele está hoje

| Peça | Como funciona | Estado |
|---|---|---|
| Captura | Windows.Graphics.Capture da janela, intervalo mínimo de 1 ms, cópia para textura própria com mipmaps | Medida: 3 a 3,7 ms do jogo apresentar até o Turbo ter o quadro |
| Camada | Janela `TOPMOST + LAYERED + TRANSPARENT + NOACTIVATE`, swapchain de composição (DirectComposition), fora das capturas | Funciona, inclusive com "tela cheia exclusiva" (que no Windows 10/11 é composta) |
| Apresentação | Uma thread acorda pouco antes de cada atualização da tela (tempo do DWM), desenha e apresenta | 1 entrega tarde em 6.226 no alvo de teste |
| Movimento | Só a rotação da câmera: yaw e pitch vindos do mouse (Raw Input), aplicados como rotação exata dos raios | Idade da câmera 4,6 a 5,1 ms contra 20 a 28 ms nativo, no alvo de teste |
| Calibração | Mede o deslocamento da imagem em uma faixa horizontal e uma vertical (perfil 1D por correlação) e acha atraso, px/contagem e campo de visão por mínimos quadrados robustos | Exata no alvo de teste; no Valorant não passou de r = 0,89 |
| Interface do jogo | Máscara por pixel: o que fica parado enquanto a câmera gira não é movido | 91 a 93 % de acerto na mira do alvo de teste |
| Bordas reveladas | Borrão do mipmap da beirada | Funciona, mas "inventa" a borda |
| Decisão de aparecer | Global: liga ou desliga a camada inteira (aprendido, jogo abaixo de 85 % da taxa da tela, sem cursor, jogo na frente) | Ver o achado 1 |
| Ampliação | Catmull-Rom com nitidez adaptativa, só com o jogo em janela | Funciona em 2× |
| Memória por jogo | Atraso, sensibilidade e campo de visão em `games.json` | Funciona |

## 2. O que as sessões reais mostraram

Última sessão real (`~/.omega/turbo/last.txt`, jogo "larp", 15 a 40 quadros/s numa tela de 240 Hz): o caso em que o
Turbo mais deveria brilhar.

1. **Escondido 99 % do tempo**, sempre pelo motivo "menu, cursor ou outra janela na frente". Esse motivo junta três
   causas (jogo fora de primeiro plano, cursor visível, checagem ao vivo falhando) e o registro não diz qual foi.
   Suspeitas fortes:
   - `cursor_over` só olha `CURSOR_SHOWING`, e muitos jogos escondem o cursor trocando-o por um cursor vazio, sem tirar
     essa marca.
   - Jogos Unreal às vezes têm a janela capturada diferente da janela em primeiro plano.
2. **Apresentação travando: mediana de 13 ms e p95 de 66 ms** na chamada `Present`, quando o alvo é menos de 0,1 ms.
   Com o jogo segurando a placa de vídeo, o pequeno desenho do Turbo espera na mesma fila da GPU, atrás de um quadro
   inteiro do jogo. **Este é o maior problema de arquitetura**: num jogo pesado, o gerador de quadros fica preso
   justamente pelo que ele quer contornar.
3. **Atraso mouse → imagem de 87,5 ms aprendido**, plausível para 20 a 40 q/s com 2 a 3 quadros na fila. É exatamente o
   atraso que a reprojeção esconde, desde que ela consiga aparecer.
4. No Valorant (08/12), a calibração não passou de r = 0,89. A medição 1D numa faixa é frágil com interface, pouca
   textura, inclinação da câmera e personagens passando.

Resumo: o núcleo (rotação exata pelo mouse) está certo e provado no alvo de teste. **O que falta é robustez no mundo
real**: aparecer quando deve, não ficar preso na fila da GPU e calibrar em jogos de verdade.

## 3. Revisão por área

### 3.1 Latência e fila da GPU (crítico)
- O desenho do Turbo e o do jogo disputam a mesma fila 3D. Hoje o Turbo não pede prioridade nenhuma.
- `GenerateMips` roda a cada quadro capturado, em resolução cheia, só para o borrão das bordas. É trabalho de GPU no pior
  momento.
- A janela é `LAYERED`. Isso força composição pelo DWM e pode impedir o plano de sobreposição do hardware (MPO). Falta
  medir com PresentMon se a camada vai para um plano próprio.

### 3.2 Modelo de movimento
- Só rotação. Andar (WASD), pular, veículos e objetos se movendo ficam congelados entre quadros reais. A 20 q/s isso
  aparece como "tremor" em tudo que não é a câmera girando.
- A extrapolação por fluxo óptico prometida no README não existe.
- Sem profundidade, a translação não pode ser reprojetada certo: objetos perto se movem mais que os longe (paralaxe).
- A previsão do mouse está desligada; nada modela a suavização ou a aceleração de mouse que alguns jogos aplicam.

### 3.3 Calibração
- O movimento vem de 2 faixas de 32 px (perfis 1D). Isso falha com:
  - interface do jogo na faixa;
  - céu ou parede lisa;
  - câmera inclinada (roll);
  - outros jogadores cruzando a faixa.
- O ajuste é global (um atraso, um px/contagem). Jogos com suavização de mouse têm resposta em "rampa", que um atraso
  puro não descreve.
- A memória por jogo é usada com confiança 1,0 artificial até a checagem ao vivo derrubar.

### 3.4 Decisão liga/desliga
- É tudo ou nada para a tela inteira. Uma pequena região "estranha" (um menu de compra transparente, um personagem
  em primeiro plano) desliga tudo, e o resultado é o achado 1.
- Os motivos ficam misturados no registro, o que impede o diagnóstico.

### 3.5 Qualidade visual
- **Máscara da interface:**
  - perde interface translúcida e animada;
  - deixa rastros, como uma cópia fraca da barra de vida e 2 px da mira;
  - recomeça do zero a cada sessão.
- **Bordas reveladas:** são inventadas (borrão), mesmo quando o Turbo já viu aquela parte do mundo segundos antes.
- **HDR:** a captura e a saída são de 8 bits (BGRA). Um jogo em HDR sairia com cores erradas.

### 3.6 Engenharia e medição
- Tudo é validado num alvo de teste que só gira na horizontal, sem andar e sem objetos se movendo.
- Não há gravação de sessões reais (mouse e quadros) para repetir e comparar versões.
- O perito ainda não mede o "FPS mostrado" contra o "FPS real" nem a idade da câmera em jogos de verdade.

## 4. Proposta: Turbo 2

A ideia central: trocar "uma camada que liga e desliga" por **um compositor de prioridade alta que sabe, pixel a pixel,
o quanto confia em cada parte da imagem**, alimentado por três camadas de movimento.

### 4.1 Compositor de alta prioridade (resolve o achado 2)
- **Fila de GPU própria e prioritária.** O desenho vai para D3D12, com uma fila de prioridade alta (`D3D12_COMMAND_QUEUE_PRIORITY_HIGH`), que a GPU pode adiantar no meio do trabalho do jogo, com o agendamento por hardware (HAGS) ligado. No D3D11 atual, o mínimo é `IDXGIDevice::SetGPUThreadPriority`.
- **Nada pesado por quadro capturado:**
  - sem `GenerateMips` em resolução cheia;
  - a borda vem do panorama (4.3);
  - a cópia é só a região do jogo.
- **Medir o caminho de apresentação com PresentMon:** composto, flip independente ou plano MPO. Se a janela `LAYERED`
  impedir o MPO, testar uma janela sem `LAYERED`, com a região de clique vazia (`SetWindowRgn`), que continua deixando os
  cliques passarem.
- **Meta:** Present < 0,5 ms no p95 com o jogo usando 99 % da GPU.

### 4.2 Movimento em três camadas, cada uma com sua confiança
1. **Câmera pelo mouse (exata):** a de hoje, mais a inclinação (roll) e um modelo da resposta do jogo ao mouse. Um
   filtro curto, aprendido, cobre jogos com suavização.
2. **Profundidade aprendida (paralaxe):** quando o jogador anda, o movimento que sobra depois de tirar a rotação é
   proporcional à proximidade de cada pixel. O Turbo acumula esse "mapa de proximidade" entre quadros reais e passa a
   reprojetar também a translação (WASD) com paralaxe correta. É o que o timewarp com profundidade faz em realidade
   virtual, mas aqui a profundidade é deduzida da própria imagem.
3. **Fluxo residual (objetos):** o que ainda sobra (personagens, veículos, efeitos) vem do fluxo óptico entre os dois
   últimos quadros reais. Ele é estimado na GPU em resolução reduzida e extrapolado para frente com limite: nunca
   adivinha mais longe que meio quadro real.

Cada camada produz um movimento e uma confiança por pixel. O quadro gerado usa a camada mais confiável em cada lugar e
volta suavemente ao quadro real onde nenhuma confia. **Fim do tudo-ou-nada:** um menu de compra só deixa de ser
reprojetado onde ele está.

### 4.3 Panorama do que já foi visto (bordas reais, não inventadas)
- Enquanto a câmera gira, o Turbo guarda os quadros reais num "mapa do ambiente" em coordenadas de yaw e pitch, em baixa
  resolução, por alguns segundos.
- A borda revelada por uma virada é preenchida com o que estava lá de verdade há instantes, e só cai no borrão quando
  nunca foi vista.
- Custa uma escrita por quadro real em uma textura de ~1024×512, e substitui o `GenerateMips`.

### 4.4 Calibração por imagem inteira, em GPU
- No lugar das 2 faixas: correspondência de blocos numa grade (por exemplo 32×18 blocos) na pirâmide de baixa
  resolução, e um ajuste robusto (RANSAC) do modelo de rotação (yaw, pitch, roll e foco) a cada quadro real.
- O mouse só entra para converter contagens em radianos, com o atraso e o filtro achados por correlação cruzada.
- Resultado: calibra com pouca textura, com interface na tela e com pessoas passando, onde as faixas falham. Também
  serve de "verdade" para a confiança da camada 1.

### 4.5 Interface do jogo aprendida e lembrada
- A máscara passa a usar estabilidade no tempo e bordas (o texto e os ícones têm contornos fortes e fixos), e aceita
  interface semitransparente.
- Ela é gravada por jogo e por resolução junto com a calibração: a sessão seguinte já começa com ela pronta.

### 4.6 Decisão explicada
- Cada motivo de esconder vira uma linha própria no registro:
  - jogo fora de primeiro plano;
  - cursor visível, com o identificador do cursor;
  - checagem ao vivo falhando, com o valor;
  - jogo já rápido;
  - aprendendo.
- `cursor_over` passa a ignorar cursor vazio e cursor preso no centro da janela (o padrão dos jogos de tiro).
- Primeiro plano: aceitar janelas do mesmo processo do jogo, não só a janela capturada.

### 4.7 Laboratório de verdade
- **Gravador de sessão:** grava mouse e quadros reduzidos de uma partida real, e roda a mesma sessão "offline" contra
  cada versão do Turbo. As métricas ficam comparáveis entre versões:
  - idade da câmera;
  - erro nas bordas;
  - rastros;
  - tempo escondido.
- **Alvo de teste novo:** cena 3D com andar, objetos em movimento, interface translúcida e HDR, para medir paralaxe e
  fluxo com verdade conhecida.
- **Perito:** grava por sessão o FPS real, o FPS mostrado, a idade da câmera estimada e o tempo ativo, e entra no
  ab-report.

### 4.8 Extras
- **HDR:** captura e cadeia em FP16 quando o monitor estiver em HDR.
- **VRR (G-Sync/FreeSync):** com a tela variável, o Turbo deve apresentar na taxa máxima estável e não "por vblank".
  Falta medir.
- **Limite de base pelo driver (M3):** segurar o jogo um pouco abaixo do máximo esvazia a fila de renderização. Isso
  corta direto parte dos 87,5 ms do achado 3.

## 5. Ordem proposta

| # | Passo | Por quê agora | Como medir | Tamanho |
|---|---|---|---|---|
| 1 | Decisão explicada + `cursor_over` e primeiro plano corrigidos (4.6) | Hoje ele fica 99 % escondido no jogo onde mais ajudaria | Tempo ativo na mesma sessão gravada: de 1 % para > 70 % | Pequeno |
| 2 | Fila de GPU prioritária, sem `GenerateMips` por quadro, medição PresentMon (4.1) | Present p95 de 66 ms mata qualquer ganho | Present p95 < 0,5 ms com o jogo a 99 % de GPU; entregas tardias < 1 % | Médio |
| 3 | Gravador de sessão e alvo de teste 3D (4.7) | Sem isso, cada melhoria seguinte é chute | Reprodutibilidade: a mesma sessão dá o mesmo resultado | Médio |
| 4 | Calibração por imagem inteira com RANSAC (4.4) | Destrava jogos reais (Valorant r 0,89) | Calibração > 0,95 em 3 jogos reais; tempo até calibrar | Médio |
| 5 | Confiança por pixel e fim do tudo-ou-nada (4.2) | Transforma "liga/desliga" em degradação suave | Tempo ativo; rastros | Médio |
| 6 | Panorama do já visto (4.3) | Bordas reais nas viradas | Erro nas bordas contra o alvo 3D | Pequeno |
| 7 | Fluxo residual para objetos (4.2, camada 3) | Personagens e veículos deixam de travar entre quadros | Erro em objetos no alvo 3D; custo de GPU < 1 ms | Grande |
| 8 | Profundidade aprendida e translação com paralaxe (4.2, camada 2) | Andar fica tão suave quanto girar | Erro em translação no alvo 3D | Grande |
| 9 | HDR, VRR e limite de base | Completa o "qualquer PC, qualquer jogo" | Por recurso | Médio |

Os passos 1 e 2 sozinhos devem transformar o Turbo de "quase nunca aparece, e trava quando aparece" em "aparece e
segura 240 q/s". Os passos 3 a 5 tornam isso confiável em jogos reais. Do 6 ao 8 está o salto de qualidade que nenhum
gerador de quadros sem injeção faz hoje: girar, andar e ver objetos se movendo, tudo com o atraso de reprojeção em vez
do atraso de interpolação.

## 6. Riscos
- **Anti-cheat:** nada muda na postura atual (não injeta, só lê tela e mouse), e a liberação continua por jogo no painel.
- **Fila prioritária:**
  - no D3D12, prioridades acima de "alta" exigem privilégio; "alta" não;
  - em GPUs sem HAGS, a preempção é mais grosseira.
- **Profundidade aprendida:** pode errar em superfícies que se mexem sozinhas (água, folhas). Por isso a confiança por
  pixel vem antes dela.
- **Custo de GPU:** a soma de tudo precisa caber em ~1 ms por quadro mostrado numa GPU de entrada. Cada passo entra com o
  seu custo medido.

## 7. Resultado (11/12/2026, mesma noite)
Os passos 1 a 7 foram implementados. O 8 (profundidade) e o 9 (HDR, VRR) ficam para depois. Os números, antes e depois, no
mesmo roteiro de estresse, estão no [README](README.md#turbo-2-11122026).

| # | Passo | Estado |
|---|---|---|
| 1 | Decisão explicada, `cursor_over`, primeiro plano | Feito. Cada motivo é contado à parte e as mudanças vão para o registro. |
| 2 | Fila de GPU prioritária, sem `GenerateMips` | Feito. `Present` com o jogo prendendo a GPU: p95 de 54 ms para 1,4 ms. |
| 3 | Gravador de sessão, alvo de teste 3D | Feito. Alvo com caminhada, pilares, objeto em movimento e carga de GPU realista. |
| 4 | Calibração por imagem inteira | Feito, na CPU sobre uma cópia pequena feita na GPU: 1,3 ms por quadro real. |
| 5 | Confiança por bloco | Feito para a interface: blocos travados entram na máscara na hora. |
| 6 | Panorama do já visto | Feito. Conteúdo dos últimos 12 quadros reais, sem interface nem bordas da janela. |
| 7 | Fluxo residual | Feito. Persistência em duas medições e transporte até o quadro mais novo. |

Três achados no caminho, que a revisão não previa:
- **Sensibilidade a 144 q/s, nas duas versões:** o tremor na chegada dos quadros (alguns ms contra 7 ms entre quadros)
  achatava a sensibilidade aprendida em 16%. Juntar passos até 25 ms resolveu.
- **Padrões repetidos enganam um deslocamento global:** decidir o movimento por 16 blocos de amostra errava viradas
  grandes em 4% dos quadros. A busca de cada bloco agora fica perto do palpite do mouse e perto do zero. Ela só se alarga
  sem mouse aprendido, ou quando nada concorda.
- **Abertura:** um bloco sem detalhe vertical "casa" em qualquer altura. Sem pesar cada eixo pelo que foi de fato medido,
  o ajuste inventava 175 px de movimento vertical.

