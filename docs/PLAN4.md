# MiniVilleAuto — plan de la phase 4 (P88 et suivants) : se rapprocher de GTA VI

Révision : 29/12/2026. Plans précédents : `PLAN.md`, `PLAN2.md`, `PLAN3.md`. Le reste du projet (P01 à P87) est mergé.

## 0. Avant tout : jouer

Le jeu a 87 prompts, plus de 900 tests et des dizaines de scénarios automatiques. Il n'a pas encore de session de 12 minutes jouée par l'humain avec trois frustrations notées (étape 0, playtests n°3 et n°4), ni de fps mesurés sur l'Iris Xe depuis la refonte graphique. **Ajouter des systèmes ne dira pas si le jeu est agréable.** Une heure de jeu notée vaut plus que n'importe quel prompt de cette liste.

Commandes :

```
cargo run -p game --release
cargo run -p game --release -- --bench --no-vsync
```

## 1. D'où vient la liste

GTA VI est sorti le 19/11/2026. Les écarts viennent de guides et de tests publiés en ligne (relevé du 29/12/2026 : gtanerd.com, wikigtavi.com, grandtheftautowiki.com, beebom.com, timesaver.gg, gameleap.com, forbes.com, mobalytics.gg). Ce sont des sources secondaires : un détail peut être faux. On reprend des **idées de jeu**, jamais un nom, un texte, un personnage, une musique ou une image.

Ce qui restera hors de portée : la taille de la carte, le doublage, les animations capturées, la densité de foule, le ray tracing. L'Iris Xe et une ville réelle de 1,2 km l'excluent. On vise les **systèmes**, pas le volume.

## 2. Les écarts, classés

Note = ce que ça change en jouant (1 à 5) ; coût = S (une session), M (deux ou trois), L (plus).

| # | Dans GTA VI | Chez nous avant la phase 4 | Note | Coût | État |
|---|---|---|---|---|---|
| 1 | Une étoile demande un témoin, une alarme ou la police ; le témoin téléphone, on peut l'en empêcher | Tout crime comptait, même dans une rue vide | 5 | M | **fait** (P88) |
| 2 | La police cherche un signalement : tenue, visage, voiture, arme. Se changer, se masquer, repeindre marche | Seul le changement de voiture aidait | 5 | M | **fait** (P88) |
| 3 | Le quartier reste surveillé après la fuite | Tout s'arrêtait d'un coup | 4 | S | **fait** (P88) |
| 4 | Voler une voiture garée demande un geste : vitre, crochet, traceur à retirer | E et on part | 4 | M | **fait** (P89) |
| 5 | Scènes de rue spontanées (vols, bagarres, gens en panne) | Une foule qui marche | 4 | M | **commencé** (P90 : vol à l'arraché) |
| 6 | Des animaux ; on caresse les chiens | Aucun | 3 | S | **fait** (P90 : chiens, pigeons) |
| 7 | Les passants filment, un réseau social commente ce qu'on fait | Rien | 4 | S | **fait** (P90) |
| 8 | Vélos, scooters, motos | Seulement du décor | 4 | M | **fait** (P91 : vélos et scooters) |
| 9 | Parachute, saut depuis un toit | Impossible de quitter un avion en vol | 4 | S | **fait** (P92) |
| 10 | Parler aux passants : saluer, provoquer | On les frappe, on les braque, on les bouscule | 4 | M | **fait** (P93) |
| 11 | Nager, plonger | La rive est un mur | 3 | M | à faire (P94) |
| 12 | Stand de tir, basket, pêche, billard, salle de sport | Course, taxi, coups de main | 3 | M | à faire (P95) |
| 13 | Coffre de voiture et armes longues qui ne tiennent pas dans la poche | Tout tient sur soi | 3 | M | à faire (P96) |
| 14 | Deux héros, on passe de l'un à l'autre | Un seul | 4 | L | à faire (P97) |
| 15 | Repaires de bandes à prendre | Aucun | 3 | L | à faire (P98) |
| 16 | Météo forte : orage, rafales, rues inondées | Pluie et brouillard | 3 | M | **commencé** (P99 : orage et rafales) |
| 17 | Patrouilles ordinaires, policiers qui interviennent sur les scènes de rue | La police n'existe que pour nous | 3 | M | à faire (P100) |

**Contre-argument à garder en tête.** Les points 14 et 15 sont ceux qui font la bande-annonce. Ils coûtent le plus et supposent des missions écrites pour deux personnages. Tant que le jeu n'a pas été joué, les faire en premier serait une erreur.

## 3. Prompts

Règles communes : celles de CLAUDE.md. Chaque prompt ajoute un scénario `--scenario=…`, des tests sur les règles pures, une section dans `PROGRESS.md`. Aucune valeur propre à une ville dans le code.

**P88 — Témoins et signalement.** Fait. `police/report.rs`, `npc/witness.rs`, `player/hood.rs`, `hud/sought.rs`.

**P89 — Voler une voiture.** Fait. `vehicle/lock.rs`, `player/breakin.rs`, `hud/lockpick.rs`.

**P90 — Rue vivante.** Fait pour les pigeons, les chiens, le vol à l'arraché, les vidéos et le fil. Reste : bagarre entre deux passants, automobiliste en panne à aider ou à voler, musicien de rue. Même moule que `npc/snatch.rs` : un tirage, une scène, une fin heureuse et une fin malhonnête.

**P91 — Deux-roues.** Fait. `player/bike.rs`. Reste : des cyclistes et des scooters dans le trafic, une moto rapide, un casque.

**P92 — Parachute et toits.** Fait. `player/skydive.rs`. Reste : des escaliers ou échelles pour monter sur un toit sans hélicoptère, des cibles d'atterrissage notées.

**P93 — Parler aux passants.** Fait. `npc/chat.rs`, `hud/speech.rs`. Reste : deux boutons sur la manette physique (toutes les touches utiles sont prises), une patience de la police qui dépend du profil, des répliques propres à l'heure et à la météo.

**P94 — Nager.**
- La rive devient franchissable vers l'eau, le corps flotte à `water_y`, nage lente ou rapide, souffle limité sous l'eau.
- Sortir par les quais bas, les escaliers et les bateaux : il faut les points de sortie dans `mapgen`.
- Une voiture qui tombe à l'eau coule, on s'en échappe.
- Risque : les colliders de bord (`map/bounds.rs`) supposent que l'eau est interdite partout.

**P95 — Activités.** Stand de tir derrière l'armurerie (les armes et les cibles existent), basket sur un terrain (tags OSM `leisure=pitch`, `sport=basketball`), pêche depuis un quai. Une activité = un module, un score, un record sauvé.

**P96 — Coffre et poches.** Deux armes longues au plus sur soi, le reste dans le coffre de la dernière voiture. Le sac de braquage ralentit.

**P97 — Deux héros.** Deux allures, deux portefeuilles, un seul monde. L'autre vit sa vie (il est quelque part sur la carte) et peut conduire pendant qu'on tire. À écrire après un playtest.

**P98 — Repaires.** Trois lieux tenus par une bande, à vider à sa façon, puis à garder. Réutilise `airfield/base.rs` (gardes, alarme).

**P99 — Météo forte.** Fait pour l'orage : éclairs, tonnerre en retard selon la distance, pluie couchée par le vent, parachute déporté (`world/storm.rs`, `--storm`). Reste : rafales sur les deux-roues, flaques profondes qui font flotter les voitures, passants qui courent s'abriter.

**P100 — Une police qui a une vie.** Rondes à pied, contrôle d'un passant, intervention sur les scènes de P90. Un conducteur peut aussi être témoin (P88 ne prend que les piétons).
