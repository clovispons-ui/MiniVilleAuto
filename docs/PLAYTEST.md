# Protocole de playtest

## 1. Protocole (PLAN.md §10)

| Quand | Qui | Format |
|---|---|---|
| Playtest n°1, fin S6 (M2) | 3 à 5 personnes, dont au moins 1 qui connaît Libourne | 1 session de 12 min chacun (le temps est noté par l'observateur : il n'y a plus de chrono dans le jeu), observation silencieuse, puis 5 questions |
| Playtest n°2, fin S9 | 3 à 5 **nouvelles** personnes | Même protocole, résultats comparés au n°1, vérification des 3 piliers |
| S10 | 1 ou 2 personnes | Build finale sur une machine propre : installation, lancement, crash, crédits visibles |

Mesures tirées des CSV de télémétrie : temps avant le premier vol, nombre de poursuites, taux d'évasion, arrestations, livraisons, fps minimum et moyen, blocages (touche R).
Mesures tirées des questions : notes de 1 à 5 (conduite, tension de la fuite, envie de rejouer) et reconnaissance des lieux.
Le prompt R4 transforme ensuite les CSV et les notes en réglages concrets.

### Préparation

1. `tools/package.sh` produit `dist/minivilleauto-<version>-linux-x86_64.tar.gz`.
2. Décompresser l'archive sur la machine de test, puis lancer `./minivilleauto` **depuis le dossier décompressé**.
3. Vérifier en 1 minute que le jeu tourne, puis relancer pour que le testeur démarre au début d'une session.
4. Préparer `playtests/<date>/notes.md` (modèle en §5).
5. Un testeur à la fois. Les autres ne regardent pas.

### Après chaque session

- Le CSV est dans `playtests/<date>/session_<date>_<heure>.csv`, à côté du binaire. Les heures sont en UTC.
- Il est réécrit toutes les minutes (ligne `progress`), au retour au menu principal (ligne `session_end`) et à la fermeture du jeu (ligne `quit`). Il n'y a plus de chrono ni d'écran de fin depuis P37 (monde libre).
- Noter dans `notes.md` quel fichier correspond à quel testeur (T1, T2…). Pas de nom de famille.

### Colonnes du CSV

`t,event,x,z,stars,fps,detail`. `t` est en secondes depuis le début de la session. `x` et `z` sont en mètres (position du joueur ou de sa voiture). `fps` est la valeur instantanée, ou la moyenne sur 5 s pour `fps_sample`.

| event | detail |
|---|---|
| `session_start` | |
| `theft` | `alarm=true` ou `alarm=false` |
| `stars_changed` | `0->1`, `1->2`… |
| `pursuit_start` | |
| `pursuit_end` | `escaped` ou `busted` |
| `delivery` | prix touché (€) |
| `delivery_refused` | |
| `unstuck_R` | |
| `fps_sample` | `min=N` : fps de la pire image des 5 dernières secondes |
| `progress` | échantillon toutes les 60 s : `money=… deliveries=… busts=… escapes=…` |
| `session_end` | retour au menu principal, mêmes champs que `progress` |
| `quit` | jeu fermé en pleine partie (`t` = temps joué) |

## 2. Consigne lue au testeur (30 s, rien d'autre)

> Tu es à Libourne, en monde libre. Tu peux voler des voitures et les livrer au garage de recel, le cylindre vert (repéré sur la minimap). Le receleur refuse si la police te cherche : sème-la d'abord. Il commande parfois un modèle précis, avec une prime. Une arrestation te coûte 20 % de ton argent. Joue 12 minutes.
> Contrôles : ZQSD ou les flèches pour marcher et conduire, Maj pour courir, E pour monter ou descendre d'une voiture, Espace pour le frein à main, la souris pour la caméra (clique dans la fenêtre d'abord). Si tu es coincé, R te remet sur la route.
> Je ne peux plus t'aider une fois que tu as commencé. Pense à voix haute si tu veux. C'est le jeu qu'on teste, pas toi.

## 3. Ce que j'observe, sans aider

Je ne réponds à aucune question pendant la partie (« Je te dirai après »). Je note avec le chrono du jeu :

- le temps avant de comprendre comment voler une voiture, et avant le premier vol ;
- s'il trouve le garage seul, et comment (distance affichée, cylindre, hasard) ;
- les moments de confusion : il s'arrête, tourne en rond, relit les contrôles, demande de l'aide ;
- les blocages (mur, voiture coincée) et s'il pense à R ;
- les réactions à voix haute : rire, juron, « c'est où ça ? », « je reconnais » ;
- les poursuites : est-ce qu'il fuit, se cache, fonce dans la police ? Est-ce qu'il comprend les étoiles ?
- les saccades visibles et l'endroit où elles arrivent ;
- ce qu'il fait à l'écran de fin : il relance seul, ou il lâche le clavier.

## 4. Les 5 questions de fin

1. Conduite : note de 1 à 5. Pourquoi ?
2. Tension de la fuite : note de 1 à 5. Pourquoi ?
3. Envie de rejouer : note de 1 à 5.
4. « Où étais-tu quand… ? » Je choisis 2 ou 3 moments notés pendant la partie (premier vol, arrestation, livraison) et je demande le lieu réel (nom de rue, place, bâtiment). Je compare avec la position `x,z` du CSV.
5. « Qu'est-ce qui t'a frustré ? »

## 5. Modèle de `playtests/<date>/notes.md`

```markdown
# Playtest n°X — <date>

Build : minivilleauto-<version> · Machine : <CPU / GPU> · Résolution : <…>

## T1 — connaît Libourne : oui / non · joue aux jeux vidéo : jamais / parfois / souvent

CSV : session_<date>_<heure>.csv

### Observations (temps de jeu → ce qui se passe)

- 00:40 — …
- 02:15 — …

### Réponses

| Question | Réponse |
|---|---|
| Conduite (1-5) | |
| Tension de la fuite (1-5) | |
| Envie de rejouer (1-5) | |
| Où étais-tu quand… ? | moment : … · réponse : … · vrai lieu : … |
| Frustrations | |

### Citations marquantes

- « … »

## Synthèse (après tous les testeurs)

| | T1 | T2 | T3 | T4 | T5 |
|---|---|---|---|---|---|
| Premier vol (s) | | | | | |
| Poursuites / évasions / arrestations | | | | | |
| Livraisons | | | | | |
| fps moyen / min | | | | | |
| Touche R | | | | | |
| Notes conduite / fuite / rejouer | | | | | |
| Lieux reconnus | | | | | |

### 3 problèmes prioritaires pour R4

1. …
2. …
3. …
```
