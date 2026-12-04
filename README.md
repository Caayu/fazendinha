# Fazendinha Vale Verde

Jogo de fazenda em pixel art, feito em Rust e WebAssembly. Plante, colha, pesque, cuide dos animais, converse com moradores e desbloqueie habilidades para melhorar sua fazenda.

**Jogue no navegador:** https://caayu.github.io/fazendinha/

## Controles

- **WASD ou setas:** andar.
- **1–9, 0 ou roda do mouse:** escolher item da barra rápida.
- **Clique esquerdo ou espaço:** usar o item selecionado.
- **Clique direito ou E:** interagir, colher e conversar.
- **I:** mochila; **H:** habilidades e criação; **R:** moradores; **M:** mapa.

O progresso pode ser salvo no navegador pelo botão **Salvar**. O jogo também salva ao iniciar um novo dia.

## Rodar localmente

Instale Rust com o alvo `wasm32-unknown-unknown` e Node.js. Depois execute:

```sh
rustup target add wasm32-unknown-unknown
npm run build
npm start
```

Abra `http://127.0.0.1:8080`. Para verificar as regras do jogo, execute `npm test` e `cargo test`.

O GitHub Pages publica o conteúdo da pasta [`web`](web/) automaticamente a cada atualização da branch `main`.
