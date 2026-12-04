# Fazendinha Vale Verde

Jogo de fazenda em pixel art, feito em Rust e WebAssembly. Plante, colha, pesque, explore a mina, cuide dos animais, converse com moradores e desbloqueie habilidades para melhorar sua fazenda.

**Jogue no navegador:** https://caayu.github.io/fazendinha/

## Controles

- **WASD ou setas:** andar.
- **1–9, 0 ou roda do mouse:** escolher item da barra rápida.
- **Clique esquerdo ou espaço:** usar o item selecionado.
- **Clique direito ou E:** interagir, colher e conversar.
- **I:** mochila; **H:** habilidades e criação; **G:** mina e elevador; **R:** moradores; **M:** mapa.

## Mina do Vale

Atravesse a Vila Mineral pela ponte e continue a leste para chegar ao terceiro mapa, a Montanha da Mina. Siga a trilha de terra até a grande caverna na encosta e entre pela abertura escura. A mina tem 100 andares com quatro regiões visuais. Equipe a picareta e quebre rochas para ganhar recursos e XP de Mineração. Ao quebrar rochas suficientes, a escada do sudeste se abre. A cada cinco andares, um checkpoint de elevador fica disponível; a cada dez, há um baú de recompensa única. Use cogumelos luminosos para recuperar energia.

## Saves locais

O botão **👤 Saves** permite criar e alternar fazendas independentes no mesmo navegador. O save antigo é migrado automaticamente para a primeira fazenda. O jogo salva a cada 20 segundos, ao sair da aba, ao iniciar um novo dia e pelo botão **Salvar**. Os dados ficam apenas no armazenamento local do navegador; perfis diferentes do navegador e dispositivos diferentes não compartilham o progresso.

## Rodar localmente

Instale Rust com o alvo `wasm32-unknown-unknown` e Node.js. Depois execute:

```sh
rustup target add wasm32-unknown-unknown
npm run build
npm start
```

Abra `http://127.0.0.1:8080`. Para verificar as regras do jogo, execute `npm test` e `cargo test`.

O GitHub Pages publica o conteúdo da pasta [`web`](web/) automaticamente a cada atualização da branch `main`.
