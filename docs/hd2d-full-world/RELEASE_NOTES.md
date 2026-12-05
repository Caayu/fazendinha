# Notas de versão — Fazendinha Vale Verde · Cozy HD-2D (mundo completo)

Versão candidata na branch `feat/cozy-hd2d-full-world`. Não publicada; aguarda a validação do
usuário jogando.

## Estabilização (rodada mais recente)

* **Portas sempre livres.** Galinhas, vacas e ovelhas não ficam mais paradas na frente do
  galinheiro, do celeiro ou do portão do pasto: elas não escolhem passear ali e, se o jogador
  esbarra nelas, dão um passo de lado. Moradores fazem o mesmo nas portas das lojas, nas saídas
  da vila e na ponte. Ninguém atravessa ninguém nem é teletransportado. Vale também para o jogo
  2D (mesma simulação). Se o animal empurrado está encostado em outros e não tem para onde ir,
  ele pede passagem ao vizinho, que se afasta primeiro (antes a vaca entre outra vaca e uma
  ovelha travava a porta do celeiro).
* **Cada ação, um golpe.** Apertar rápido não perde nem junta comandos: cada um mostra o próprio
  golpe, muda o mundo no quadro do impacto e gasta energia uma vez. Trocar de ferramenta no meio
  do golpe não troca a ferramenta da mão; trocar de mapa no meio do golpe não deixa lascas
  voando no mapa novo. Pescar não dispara mais as animações de carinho, colheita e rega.
* **Inverno de verdade.** Grama e flores não ficam mais verdes na neve: mato seco, capim
  dobrado, flores secas e grama cor de palha entre a neve. Árvores de folha larga ficam nuas;
  pinheiros, arbustos e jardineiras continuam verdes sob a neve. A mata da fazenda ganhou
  pinheiros. Copas das árvores mais macias.
* Plantar e tosquiar: a mão alcança a semente e a lã (antes ficava a alguns pixels de distância).
* Fazer carinho com o balde ou a tesoura na mão mostra o carinho, não a ordenha ou a tosquia.

## O que muda para quem joga

* **Personagens vivos.** O fazendeiro, os nove moradores, as vacas, ovelhas e galinhas foram
  redesenhados com mais detalhe e volume. Ao usar uma ferramenta, o braço e a ferramenta se mexem
  de verdade (preparo, golpe, retorno), e a terra só muda no momento do golpe, com lascas,
  terra, faíscas ou gotas. Pescar, colher, plantar, ordenhar, tosquiar e fazer carinho têm
  animação própria; os animais respiram, piscam, pastam e pulam de alegria.
* **Cenário mais rico.** Árvores mais cheias (com frutas no verão e outono), rochas com musgo,
  taboas e pedrinhas na beira do lago e do rio, celeiro e galinheiro com tábuas, janelas,
  floreiras, lanterna e cata-vento.
* **Estações no ar.** Pétalas na primavera, sementes flutuando no verão, folhas caindo no
  outono, neve no inverno e respingos no chão quando chove; cores levemente mais quentes nas
  horas douradas.
* **O mundo inteiro em HD-2D.** Os 11 mapas do jogo — Fazenda, Casa, Celeiro, Galinheiro, Vila
  Mineral, Armazém, Rancho, Ferraria, Taverna, Montanha e a Mina de 100 andares em 4 biomas — com
  as 4 estações, ciclo de dia e noite e chuva. Antes, o experimento ficava preso na Fazenda.
* **Mesmas regras do jogo 2D.** A simulação é a mesma; o HD-2D só desenha e recebe comandos.
  Lojas, presentes, culinária, habilidades, decoração, reforma da casa, mina, pesca, animais e
  calendário funcionam igual.
* **Interface completa**: título, 3 espaços de save, criação com nome, pausa, resumo da manhã,
  diálogos com retrato, 4 lojas, cozinha, mochila (com troca de espaços), habilidades, decoração,
  moradores, mapa ilustrado com “Dormir agora”, elevador da mina, confirmações.
* **O que você vê é o que acontece.** A retícula mostra exatamente o tile que o clique/toque vai
  afetar; fora do alcance ela fica vermelha e nada acontece. Cliques na interface nunca chegam ao
  mundo.
* **Toque** funciona na interface e no mundo (tablets e navegador); um dedo na tela tem
  prioridade sobre o cursor do mouse. Arrastar o dedo rola listas e painéis (lojas, mochila,
  moradores); um botão tocado só age quando o dedo levanta sem ter arrastado.
* **Sem engasgos no início**: os gráficos são preparados atrás da tela de carregamento
  (“Preparando os gráficos”), em vez de travar os primeiros quadros, a primeira noite ou o
  primeiro bioma da mina.
* **Saves de verdade**: desktop em `%APPDATA%\FazendinhaValeVerde\hd2d` com gravação atômica e
  cópia de segurança; navegador em `localStorage` próprio, gravando também ao ocultar ou fechar a
  aba. Importação explícita dos saves do jogo 2D (os originais não são tocados) e de arquivos
  `.faz` — no navegador, pelo seletor de arquivos do sistema.
* **Desempenho** medido na máquina-alvo: muito acima das metas no desktop (1440p 164–503 FPS por
  cena, 4K 274–325) e 120 FPS no navegador a 1920×1080 (teto da tela); ver PERFORMANCE.md.

## Correções nesta etapa (destaques)

* Fazenda apagada voltava ao reabrir o jogo (BUG-20).
* Tocar/clicar um animal com ordenhadeira, tesoura ou feno agia no animal mais próximo do jogador,
  não no tocado — corrigido no núcleo, vale também para o 2D (BUG-25).
* Navegador: fechar a aba podia perder até 20 s de jogo (BUG-23).
* Toque desviado para a posição do mouse em telas de toque (BUG-26).
* Toast e janelas cobrindo a barra de botões e a hotbar (BUG-21); mina escura demais (BUG-22).

Lista completa com causas raiz em BUG_REGISTRY.md.

## Limitações conhecidas

* O `.wasm` tem 63,8 MB (primeiro carregamento no navegador mais lento).
* Navegador: a tela “Preparando os gráficos” fica cerca de 8 s na primeira carga (5 s com cache);
  é o preço de não travar dentro do jogo. `?warmup=0` desliga.
* Navegador: quadros isolados de ~1 s apareceram nas medições do Chrome, com e sem o
  pré-aquecimento; tudo indica limitação da aba sem foco, mas não está comprovado (OBS-02).
* Desktop no Vulkan com FPS sem limite: a memória do processo sobe ~1,4 MB/min (OPEN-04); com
  vsync, o padrão, ficou estável. Não vem das trocas de mapa.
* Desempenho medido só na RX 7700 XT; hardware modesto não foi testado.
