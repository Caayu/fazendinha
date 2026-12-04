# Fazendinha Vale Verde

Jogo de fazenda em pixel art, feito em Rust e WebAssembly. Plante, colha, pesque, explore a mina, cuide dos animais, converse com moradores e desbloqueie habilidades para melhorar sua fazenda.

**Jogue no navegador:** https://caayu.github.io/fazendinha/

## Controles

- **WASD ou setas:** andar.
- **1–9, 0 ou roda do mouse:** escolher item da barra rápida.
- **Clique esquerdo ou espaço:** usar o item selecionado.
- **Clique direito ou E:** interagir, colher e conversar.
- **I:** mochila; **H:** habilidades e criação; **B:** ateliê de decoração; **C:** caderno de receitas; **G:** mina e elevador; **R:** moradores; **M:** atlas ilustrado do vale com sua posição; **Esc:** menu do jogo.

## Cozinha

Converse com Ann, Karen, Cliff, Popuri e Gray para aprender seis receitas; algumas exigem mais amizade. Abra o caderno com **C** para ver ingredientes e pratos descobertos. Dentro da casa, interaja com o fogão ou abra o caderno para cozinhar usando itens da mochila. Cada prato rende XP de Culinária. Coloque o prato na barra rápida e use para recuperar energia; alguns também concedem bônus temporários para ferramentas, colheita, pesca, caminhada ou mineração. O bônus ativo aparece na HUD, termina ao dormir e é salvo junto com a fazenda. A habilidade **Tempero de Mestre** prolonga os efeitos.

## Personalização

Abra o ateliê com **B** ou **🎨 Decorar**. Compre caminhos e cercas para a fazenda, ou tapete, mesa, vaso e luminária para o interior da casa. Equipe o item pela mochila e clique em um espaço livre próximo; use a picareta para recolhê-lo. O ateliê também oferece duas reformas da fachada e três cores de telhado. Decorações e reformas são salvas com a fazenda.

## Menu e saves

O jogo abre no menu principal: **Continuar** retoma o último save, **Iniciar jogo** mostra três espaços para criar ou escolher fazendas e **Carregar** lista os saves existentes. Durante o jogo, **Esc** ou o botão **Menu** pausa a partida; ali é possível continuar, salvar, carregar outra fazenda ou sair para o menu principal. Os saves ficam neste navegador e dispositivo. Saves criados antes da limitação de três espaços são preservados.

## Mina do Vale

Atravesse a Vila Mineral pela ponte e continue a leste para chegar ao terceiro mapa, a Montanha da Mina. Siga a trilha de terra até a grande caverna na encosta e entre pela abertura escura. A mina tem 100 andares com quatro regiões visuais. Equipe a picareta e quebre rochas para ganhar recursos e XP de Mineração. Ao quebrar rochas suficientes, a escada do sudeste se abre. A cada cinco andares, um checkpoint de elevador fica disponível; a cada dez, há um baú de recompensa única. Use cogumelos luminosos para recuperar energia.

## Saves locais

O botão **👤 Saves** abre a tela de carregamento; novas fazendas são criadas em **Iniciar jogo**. O save antigo é migrado automaticamente para o primeiro espaço. O jogo salva a cada 20 segundos, ao sair da aba, ao iniciar um novo dia e pelo botão **Salvar**. Perfis diferentes do navegador e dispositivos diferentes não compartilham o progresso.

## Rodar localmente

Instale Rust com o alvo `wasm32-unknown-unknown` e Node.js. Depois execute:

```sh
rustup target add wasm32-unknown-unknown
npm run build
npm start
```

Abra `http://127.0.0.1:8080`. Para verificar as regras do jogo, execute `npm test` e `cargo test`.

O GitHub Pages publica o conteúdo da pasta [`web`](web/) automaticamente a cada atualização da branch `main`.
