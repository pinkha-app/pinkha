# Contrat de publication — app ↔ `pinkha-api`

Phase 5 de [`PINKHA-CLOUD.md`](PINKHA-CLOUD.md) § 6 : **une feuille → une page
web** sur `pages.pinkha.app`, sans compte. L'infrastructure est dans
[`server/terraform/`](../../server/terraform/README.md) (pas encore appliquée).
Les types de ce contrat vivent dans le crate
[`crates/publish-api`](../../crates/publish-api) : l'app et le serveur en
dépendent tous les deux, donc un changement du contrat passe dans **une seule
PR**.

Le serveur est [`server/api`](../../server/api/README.md).

Rédigé le 2026-12-16 par Pinkha Manager (côté serveur) ; côté app : Pinkha.

## 1. Vue d'ensemble

```
app ─① POST /attest/challenge ─────────────► pinkha-api ── DynamoDB pinkha-pages
    ─② POST /attest/keys  (attestation) ───►     │
    ─③ POST /pages        (assertion) ─────►     │  réserve un id, rend un jeton
    ─④ PUT  /pages/{id}   (jeton + assertion,    │
                           manifeste) ─────►     │  rend des PUT présignés
    ─⑤ PUT  <URL présignée> (octets) ──────────────────────► S3 pinkha-pages-…
    ─⑥ DELETE /pages/{id} (jeton seul) ────►     │  efface les objets
lecteur ── https://pages.pinkha.app/<id> ──► CloudFront ──► S3
```

| Étape | Fréquence |
|---|---|
| ① ② | une fois par installation de l'app (clé App Attest de l'appareil) |
| ③ | une fois par feuille publiée |
| ④ ⑤ | à chaque publication ou mise à jour |
| ⑥ | pour dépublier |

**Invariant : la Lambda ne voit jamais un octet de page.** Elle vérifie, puis
signe des URL ; l'app envoie le HTML et les images droit à S3.

## 2. Pourquoi deux temps (`POST` puis `PUT`)

Le HTML référence ses images par `/<id>/<nom>`. L'app doit donc connaître l'id
**avant** de rendre le HTML. `POST /pages` réserve l'id ; `PUT /pages/{id}`
porte le contenu. Une mise à jour n'est qu'un nouveau `PUT`.

Un id réservé mais jamais rempli ne coûte rien (pas d'objet S3) et répond 404.

## 3. Formats

| Valeur | Format | Exemple |
|---|---|---|
| `page_id` | 16 octets aléatoires, base32 minuscule sans remplissage — 26 car. `[a-z2-7]` | `k3v7q2mzx4a6ndt5ry2hwe7bpu` |
| jeton | `pkp_` + 32 octets aléatoires en base64url sans remplissage — 47 car. | `pkp_…` |
| nom d'image | `<sha256 hex de l'image>.<ext>`, `ext` ∈ `jpg png gif webp` | `9f86d0…0a08.jpg` |
| `key_id` | tel que `DCAppAttestService.generateKey` le rend (base64 standard) | — |
| octets binaires dans le JSON | base64 standard | — |
| empreintes | SHA-256 en hexadécimal minuscule | — |

**Le jeton.** Le serveur le génère, le rend **une seule fois** (réponse de
`POST /pages`) et ne garde que son SHA-256. Le présenter vaut droit de mettre à
jour et de dépublier. Côté app : Trousseau **synchronisé**
(`kSecAttrSynchronizable`), service `app.pinkha.pages`, compte = `page_id` —
ainsi l'iPad peut dépublier ce que l'iPhone a publié. Le préfixe `pkp_` permet
aux scanners de secrets de le reconnaître. Le jeton ne s'écrit jamais dans le
vault ; l'id, lui, est public (il est dans l'URL).

**Les noms d'image adressés par contenu** : une image inchangée garde son nom,
le serveur sait qu'elle est déjà là, et ne redemande pas son envoi.

### Ce qui reste dans l'app, hors du contrat

- **Le Trousseau** — deux services, deux portées :

  | Service | Synchronisé | Compte | `kSecAttrGeneric` | `kSecAttrLabel` | Donnée |
  |---|---|---|---|---|---|
  | `app.pinkha.pages` | oui | `page_id` | `leaf_id` | URL de la page | le jeton |
  | `app.pinkha.attest` | **non** | — | — | — | le `key_id` |

  Le `key_id` ne se synchronise pas : sa clé privée est dans la Secure
  Enclave d'un seul appareil. Un autre appareil enregistre sa propre clé
  (① ②) et signe avec elle ; le jeton, lui, suffit à dépublier de partout.
- **La carte `leaf_id → page_id`** : le serveur ne connaît aucune feuille.
  L'élément du jeton porte les deux, donc chaque appareil sait ce qui est
  publié sans toucher au format du vault.
- **Les liens entre feuilles** : une feuille publiée devient un lien vers sa
  page (l'URL lue dans `kSecAttrLabel`) ; le titre d'une feuille **non
  publiée** est **masqué** (décision de Gloire). Publier ou dépublier une
  feuille republie les pages qui la citent.
- **Les sous-pages** : une page = une feuille. Publier les sous-pages est une
  **case optionnelle, décochée par défaut** (décision de Gloire) : N pages,
  N jetons, enfants d'abord, pour que les liens du parent existent quand il
  part. Le serveur n'y voit rien.

## 4. App Attest

Ce que le serveur exige, et pourquoi : une publication anonyme invite
l'hameçonnage hébergé sur notre domaine. App Attest prouve que la requête vient
de **l'app Pinkha authentique, sur un vrai appareil Apple**.

### 4.1 Enregistrer la clé (① ②)

1. `generateKey()` → `key_id`, gardé dans le Trousseau **non synchronisé**
   (la clé privée est dans la Secure Enclave de cet appareil seul).
2. `POST /attest/challenge` → `challenge` (32 octets, valable 5 min, usage
   unique).
3. `attestKey(key_id, clientDataHash: SHA256(challenge))` → `attestation`.
   `challenge` désigne ici les **32 octets décodés** du base64, pas la
   chaîne : le serveur hache les octets.
4. `POST /attest/keys` avec `{key_id, attestation, challenge}`.

Le serveur vérifie, selon « Validating apps that connect to your server »
d'Apple :

| Contrôle | Attendu |
|---|---|
| chaîne `x5c` | remonte à l'**Apple App Attestation Root CA** |
| nonce (extension `1.2.840.113635.100.8.2`) | `SHA256(authData ‖ SHA256(challenge))` |
| clé publique | son SHA-256 = `key_id` |
| `rpIdHash` | `SHA256("N49VNC2G57.com.gloiiire.pinkha")` |
| compteur | 0 |
| `aaguid` | `appattest` + 7 octets nuls (production) ; `appattestdevelop` refusé en production |
| `credentialId` | = `key_id` |
| `challenge` | existe, non expiré, consommé à cet appel |

Puis il garde la clé publique et le compteur. 204 en cas de succès.

### 4.2 Signer une requête (③ ④)

Pour chaque `POST /pages` et `PUT /pages/{id}` :

```
client_data      = "{MÉTHODE}\n{chemin}\n{sha256 hex du corps}"
clientDataHash   = SHA256(client_data)
assertion        = generateAssertion(key_id, clientDataHash)
```

- `chemin` : sans hôte ni requête, ex. `/pages/k3v7q2mzx4a6ndt5ry2hwe7bpu`.
- Corps vide (le `POST /pages`) : SHA-256 de la chaîne vide.
- En-têtes : `X-Pinkha-Attest-Key: <key_id>`, `X-Pinkha-Assertion: <base64>`.
- `publish_api::client_data(method, path, body)` le calcule ; l'app et le
  serveur appellent la même fonction.

Le serveur vérifie la signature sur `SHA256(authenticatorData ‖ clientDataHash)`,
le `rpIdHash`, et que **le compteur dépasse strictement** le dernier vu — puis
l'enregistre. Ce compteur est la parade au rejeu, d'où **pas de challenge par
requête**.

> **Conséquence pour l'app : une seule requête signée à la fois par clé.**
> Deux assertions envoyées en parallèle peuvent arriver dans le désordre, et
> la seconde serait refusée (`attest_counter`). Sérialiser les appels ③ ④.

`401 attest_key_unknown` (réinstallation, base vidée) → l'app refait ① ② avec
une **nouvelle** clé, puis rejoue la requête.

### 4.3 Là où App Attest manque

- **Simulateur** : `isSupported == false`. Pas de publication depuis le
  simulateur ; les tests passent par un serveur local qui désactive le contrôle
  (variable `ATTEST_MODE=off`, refusée si `AWS_LAMBDA_FUNCTION_NAME` est
  défini).
- **Mac** : non vérifié. À mesurer sur l'appareil avant de promettre la
  publication sur Mac.
- **`DELETE` n'exige pas App Attest** : retirer du contenu n'est jamais un abus,
  et dépublier doit marcher partout où le jeton est.

## 5. Routes

Hôte : l'adresse `execute-api` d'abord, `api.pinkha.app` ensuite
(`api_domain`). Corps et réponses en JSON UTF-8.

### `POST /attest/challenge`

→ `200 {"challenge": "<base64>", "expires_in": 300}`

### `POST /attest/keys`

```json
{ "key_id": "<base64>", "attestation": "<base64 CBOR>", "challenge": "<base64>" }
```

→ `204`. Erreurs : `attestation_invalid`, `challenge_invalid`.

### `POST /pages` — assertion

Corps vide. → `201`

```json
{ "page_id": "k3v7q2mzx4a6ndt5ry2hwe7bpu",
  "token":   "pkp_…",
  "url":     "https://pages.pinkha.app/k3v7q2mzx4a6ndt5ry2hwe7bpu" }
```

**`url` fait autorité** : le serveur la forme avec son `PAGES_HOST`, propre à
chaque environnement. L'app la garde telle quelle (`kSecAttrLabel`) et s'en
sert pour les liens, plutôt que de la recomposer.

**Une réservation compte comme une page vivante** de la clé, même sans
`PUT`. Si la publication échoue après ce `POST`, l'app fait un
`DELETE` avec le jeton. Pour que ce soit toujours possible, le jeton entre
dans le Trousseau **avant** toute autre étape. Au lancement, l'app reprend
les réservations restées sans contenu et les supprime. Le serveur, lui, ne
nettoie rien : voir § 10.

### `PUT /pages/{id}` — `Authorization: Bearer <jeton>` + assertion

Le **manifeste** complet de la page ; il remplace le précédent.

```json
{ "html":   { "sha256": "<hex>", "size": 48213 },
  "assets": [ { "name": "<sha256>.jpg", "sha256": "<hex>", "size": 182044 } ] }
```

→ `200`

```json
{ "url": "https://pages.pinkha.app/<id>",
  "uploads": [
    { "key": "<id>",
      "url": "https://pinkha-pages-….s3.eu-west-3.amazonaws.com/<id>?X-Amz-…",
      "headers": { "Content-Type": "text/html; charset=utf-8",
                   "Content-Length": "48213",
                   "Cache-Control": "max-age=60",
                   "x-amz-checksum-sha256": "<base64>" } } ],
  "expires_in": 900 }
```

- `uploads` liste **seulement** ce qui manque : le HTML (toujours, s'il a
  changé) et les images absentes. L'app envoie chaque objet par
  `PUT <url>` avec **exactement** ces en-têtes : ils sont signés, S3 refuse
  toute autre valeur — et `x-amz-checksum-sha256` lui fait vérifier les octets.
- Les images de l'ancien manifeste absentes du nouveau sont effacées par le
  serveur, dès ce `PUT`. Jusqu'à l'arrivée du nouveau HTML (quelques
  secondes), l'ancien peut donc montrer une image manquante — sauf chez les
  lecteurs qui l'ont en cache.
- **Ordre d'envoi : les images d'abord, le HTML en dernier**, pour qu'un
  lecteur ne voie jamais une page dont les images manquent.
- `Content-Type` des images : déduit de l'extension (`image/jpeg`,
  `image/png`, `image/gif`, `image/webp`). `Cache-Control: public,
  max-age=31536000, immutable` (le nom change avec le contenu).

### `DELETE /pages/{id}` — `Authorization: Bearer <jeton>`

→ `204`. Efface le HTML, les images et l'entrée. Visible chez les lecteurs en
**5 min au plus** pour le HTML (cache CloudFront), une heure au plus pour une
image déjà en cache (`max_ttl`) ; un navigateur qui a déjà l'image la garde.

### `GET /health`

→ `200 {"status": "ok"}`

## 6. Le HTML attendu

La CSP de `pages.tf` le contraint, et le serveur ne voit pas le HTML pour le
corriger : **c'est au rendu Rust de le tenir.** Ce rendu est décrit dans
[`PAGES.md`](PAGES.md).

```
default-src 'none'; img-src 'self' data:; style-src 'self' 'unsafe-inline';
font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'
```

- Un document complet, UTF-8, `<!doctype html>`, `lang` renseigné.
- **Aucun JavaScript** : ni `<script>`, ni attribut `on*`, ni URL
  `javascript:`. (La CSP les bloquerait ; ne pas en émettre reste la règle.)
- Styles : un `<style>` en ligne et des `<span style>`. Polices du système.
- **Mode sombre obligatoire** : `<meta name="color-scheme" content="dark
  light">` et `@media (prefers-color-scheme: dark)`, contraste **≥ 7:1**
  dans les deux thèmes (l'auteur lit avec une basse vision).
- Images : `<img src="/<id>/<nom>" alt="…">`, formats JPEG, PNG, GIF, WebP.
  **Pas de SVG** (un SVG peut porter du script). HEIC converti en JPEG.
- HTML brut passé tel quel (`<span style>`, blocs de plugins) : **assaini**
  par liste blanche de balises et d'attributs.
- Liens externes : `rel="noopener noreferrer"`.
- `<meta name="robots" content="noindex">`, toujours — une page « non
  listée » ne doit pas finir dans un moteur de recherche (décision de Gloire,
  2026-12-16).

## 7. Limites

Réglables par variables d'environnement de la Lambda ; valeurs de départ :

| Portée | Limite | Erreur |
|---|---|---|
| HTML | 2 Mio | `413 too_large` |
| une image | 10 Mio | `413 too_large` |
| une page | 100 images, 50 Mio en tout | `413 too_large` |
| une clé, par jour | 20 `POST /pages`, 200 `PUT` | `429 quota_exceeded` |
| une clé | 200 pages vivantes | `429 quota_exceeded` |
| **tout le service** | **20 Gio**, **200 000 objets** | `507 storage_full` |
| tout le service | 2 requêtes/s, rafale 5 (API Gateway) | `429` d'API Gateway |

**Pourquoi un plafond global** : le throttling borne les *requêtes*, pas les
*octets*. Sans plafond, 2 requêtes/s × 50 Mio rempliraient S3 sans limite.
Avec : au pire 20 Gio stockés et 200 000 PUT S3, une fois.

**Le pire des cas, en volume** (les prix restent à vérifier sur les pages
tarifaires d'AWS avant l'`apply`, cf. README de `server/terraform/`) :

| Poste | Borne |
|---|---|
| requêtes API Gateway + Lambda | 2/s × 2 678 400 s = **5,36 M par mois** |
| stockage S3 | **20 Gio** |
| PUT S3 | **200 000** objets |
| sortie CloudFront | plan flat-rate Free : plafond dur |

## 8. Erreurs

Toutes au format :

```json
{ "error": "quota_exceeded", "message": "20 pages created today for this key." }
```

| Statut | `error` | Ce que l'app fait |
|---|---|---|
| 400 | `payload_invalid` · `attestation_invalid` | bug : journaliser |
| 401 | `attest_required` · `attest_invalid` · `attest_counter` | `attest_counter` : rejouer une fois, sérialisé |
| 401 | `attest_key_unknown` | refaire ① ②, rejouer |
| 401 | `challenge_invalid` | redemander un challenge |
| 403 | `token_invalid` | jeton perdu ou faux : proposer de republier sous un nouvel id |
| 404 | `page_not_found` | dépublier localement |
| 413 | `too_large` | dire laquelle des limites |
| 415 | `unsupported_type` | bug du rendu (extension non admise) |
| 429 | `quota_exceeded` | afficher, ne pas réessayer seul |
| 507 | `storage_full` | afficher « publication indisponible » |
| 500 | `internal` | l'utilisateur réessaie ; pas de reprise automatique |

Réessayer est sans danger : un `PUT` rejoué avec le même manifeste ne
redemande que les envois manquants. Un `POST /pages` rejoué crée une autre
réservation, que l'app supprime si elle ne s'en sert pas (§ 5).

> ⚠️ **Le 429 du throttling vient d'API Gateway, pas de nous** : son corps est
> `{"message":"Too Many Requests"}`, sans champ `error`. L'app doit traiter un
> 429 sans `error` comme « réessayer dans quelques secondes ».

## 9. Ce que le serveur garde

| Entrée (`pk`) | Contenu | Durée |
|---|---|---|
| `page#<id>` | SHA-256 du jeton, `key_id` créateur, manifeste, dates | jusqu'à la dépublication |
| `key#<key_id>` | clé publique App Attest, compteur, compteurs de quota | tant qu'elle sert |
| `challenge#<valeur>` | rien d'autre | 5 min (TTL DynamoDB) |
| `quota#global` | octets et objets stockés | toujours |

**Aucune adresse IP, aucun nom, aucune adresse mail.** Les journaux Lambda
(14 jours) ne portent ni IP ni jeton. Le `key_id` est un pseudonyme d'appareil :
il sert aux quotas et à bannir une clé abusive.

## 10. Hors de ce contrat, à trancher

- **Le lien « signaler »** de chaque page (PINKHA-CLOUD § 6) : la CSP interdit
  les formulaires (`form-action 'none'`). Cible proposée : une page du site
  (`pinkha.app/report?page=<id>`), à construire dans `landing-page`.
- **Bannir une clé ou retirer une page signalée** : à la main (DynamoDB +
  S3) au début ; un outil viendra si les signalements arrivent.
- **Réservations abandonnées, côté serveur** : aujourd'hui, c'est l'app qui
  les supprime (§ 5). Un TTL DynamoDB sur les pages sans `PUT` ne suffirait
  pas : une suppression par TTL ne passe par aucune condition, et le compteur
  `live_pages` de la clé resterait faux. Il faudrait un consommateur de
  DynamoDB Streams qui le décrémente. À construire seulement si des clés
  atteignent leur plafond de 200 pages vivantes.
