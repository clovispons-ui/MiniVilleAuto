# Avancement — MiniVilleAuto

Dernière mise à jour : 15/12/2026 (P01).

## Prompts

| Prompt | Sujet | Statut |
|---|---|---|
| P01 | Toolchain, workspace, CI | en cours (en attente du « OK merge ») |
| P02 | Récupération des données brutes | à faire |
| P03 | mapgen : bâtiments | à faire |
| P04 | mapgen : routes, eau, sol, points de jeu, aperçu SVG | à faire |
| P05 | Contrat partagé et rendu de la map | à faire |
| P06 | Colliders et voiture arcade | à faire |
| P07 | Joueur à pied, monter/descendre, caméra 3e personne | à faire |
| P08 | Performance, éclairage, qualité | à faire |
| P09 | Caméra anti-murs, bords de la map, déblocage | à faire |
| P10 | Graphe routier | à faire |
| P11 | Voitures garées et vol | à faire |
| P12 | Niveau de recherche et HUD | à faire |
| P13 | Apparition et poursuite | à faire |
| P14 | Arrestation, évasion, déblocage de l'IA | à faire |
| P15 | Session, garage de recel, score | à faire |
| P16 | Télémétrie, build de playtest, protocole | à faire |
| P17 | Façades | à faire |
| P18 | Toits | à faire |
| P19 | Voitures CC0 | à faire |
| P20 | Personnage animé CC0 | à faire |
| P21 | Repères et noms de rues | à faire |
| P22 | Audio | à faire |
| P23 | Menus, pause, crédits, options | à faire |
| P24 | Réglages après playtest | à faire |
| P25 | Livraison | à faire |

Prompts mergés sur `main` : 0/25.

## P01 — Toolchain, workspace, CI

### Fait

- Toolchain vérifiée : rustc 1.100.1, clang 21.1.8, mold 2.40.4, vulkaninfo liste l'Intel Iris Xe (RPL-U), pilote Mesa (ANV).
- Workspace Cargo (resolver 3, edition 2024) : `crates/mapgen` (lib + bin, serde/serde_json) et `crates/game` (bevy 0.20.1, avian3d 0.8.0, inspecteur 0.38.0 derrière la feature `dev`).
- `crates/game` : une fenêtre avec un cube éclairé (lumière ponctuelle, sans ombres) et une caméra. L'inspecteur du monde s'affiche avec `--features dev`.
- Profils dev : opt-level 1 pour nos crates, 3 pour les dépendances. `.cargo/config.toml` : clang + mold.
- CI GitHub Actions (ubuntu-24.04) : build, clippy `-D warnings`, tests, sans la feature `dev`.
- `.gitignore`, `LICENSE` (MIT), `assets/CREDITS.md`.

### Mesures de compilation (`cargo build -p game --features dev`)

Dépendances déjà téléchargées (`cargo fetch`) : les temps ci-dessous sont des temps de compilation seuls. Machine : 12 cœurs, 15 Go de RAM.

| Mesure | Durée |
|---|---|
| Première compilation complète | 709 s (11 min 49 s) |
| Recompilation après une modif triviale de `main.rs` | 1,2 s (commentaire) ; 1,5 s (couleur du cube changée) |

Adaptateur vu au lancement : `AdapterInfo { name: "Intel(R) Iris(R) Xe Graphics (RPL-U)", device_type: IntegratedGpu, driver: "Intel open-source Mesa driver", backend: Vulkan, … }`

### Réglages choisis

- `[profile.dev.package."*"] debug = false` : pas d'infos de debug pour les dépendances. Raison : il ne restait que 7,8 Go libres sur le disque. Effet : `target/` plus petit et édition de liens plus rapide. Les backtraces de notre code gardent les numéros de ligne.
- CI : `CARGO_INCREMENTAL=0` et `CARGO_PROFILE_DEV_DEBUG=0`, pour un cache plus léger.
- Lumière de la scène de test : `PointLight::default()`, sans ombres (budget : une seule lumière avec ombres, ajoutée en P08).

### Reste

- Après le « OK merge » : `git push`, puis vérifier que la CI est verte.

### Problèmes connus

- Disque presque plein : 2,5 Go libres après P01 (98 % utilisé). `target/` fait 4,3 Go : un arbre Bevy avec `dynamic_linking` (feature `dev`) plus un arbre sans (clippy et tests, comme en CI). Une build `--release` (P05) ajoutera plusieurs Go : libérer de la place avant, ou lancer `cargo clean`.
- Cargo 1.100 signale les dépendances inutilisées (`cargo::unused_dependencies`). Le lint est coupé dans `crates/*/Cargo.toml` tant que serde et avian3d ne servent pas (P03 et P06).
- Aucun test unitaire pour l'instant : P01 n'ajoute aucune logique pure.
- Bevy 0.20 utilise les scènes BSN (`bsn_list!`) dans ses exemples officiels. Le code du jeu utilise l'API classique `commands.spawn`, qui marche toujours (même choix que les exemples de l'inspecteur 0.38).
