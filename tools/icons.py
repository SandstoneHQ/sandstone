"""Makes assets/icons.txt, the icons and logos that Canvas finds besides its own. Run: python3 -I tools/icons.py TABLER SIMPLE
TABLER is the folder of @tabler/icons (MIT), SIMPLE the one of simple-icons (CC0). One line for each, with tabs between:
group, key, name, other words for it, color, and what is drawn."""
import json, re, sys
from pathlib import Path

tabler, simple = Path(sys.argv[1]), Path(sys.argv[2])
here = Path(__file__).resolve().parent.parent
own = (here / "src/apps/canvas/shapes.rs").read_text()
had = set(re.findall(r'Shape \{ key: "([^"]+)"', own))

# Those that only differ by a small sign at their corner would be in the way.
SIGNS = "bolt cancel code cog dollar down exclamation minus off pause pin question share up edit x plus search star heart check".split()
LEFT_OUT = {"Letters", "Numbers", "Brand", "Text", "Extensions"}
GROUPS = [
    ("People", ["Mood", "Gender", "Gestures", "Health"]), ("Work", ["Document", "Charts", "Communication", "E-commerce", "Currencies"]),
    ("Technology", ["Devices", "Computers", "Database", "Development", "Version control", "Logic", "Electrical"]),
    ("Places and travel", ["Buildings", "Map", "Vehicles"]), ("Nature and food", ["Nature", "Animals", "Weather", "Food"]),
    ("Free time", ["Sport", "Games", "Media", "Photography"]), ("Forms and arrows", ["Shapes", "Arrows", "Math", "Symbols", "Badges", "Zodiac"]),
    ("Other", ["System", "Design", "Laundry"]),
]
info = json.loads((tabler / "icons.json").read_text())
nodes = json.loads((tabler / "tabler-nodes-outline.json").read_text())
out, seen = [], set()
for group, cats in GROUPS:
    for name in sorted(info):
        x = info[name]
        if x["category"] not in cats or x["category"] in LEFT_OUT or name not in nodes: continue
        base, _, end = name.rpartition("-")
        if end in SIGNS and base in nodes: continue
        # The same thing with another number is another drawing of it. One is enough.
        if re.fullmatch(r"\d+", end) and base in nodes: continue
        body = "".join("<%s %s/>" % (tag, " ".join('%s="%s"' % (k, v) for k, v in a.items())) for tag, a in nodes[name])
        said = name.replace("-", " ")
        also = " ".join(sorted({str(t).lower() for t in x["tags"]} - set(said.split())))
        assert "\t" not in body + also and "\n" not in body + also
        out.append("\t".join([group, "icon-" + name, said[0].upper() + said[1:], also, "", body]))
        seen.add(name)

# Logos of what people draw and write about. They belong to their owners and only name their products.
LOGOS = """notion obsidian evernote trello asana jira confluence linear clickup basecamp miro airtable todoist monday zoom discord telegram whatsapp signal
messenger instagram facebook x tiktok youtube twitch reddit pinterest snapchat threads bluesky mastodon medium substack ghost wordpress wix squarespace webflow
shopify woocommerce bigcommerce magento etsy ebay paypal klarna visa mastercard americanexpress applepay googlepay cashapp wise revolut bitcoin ethereum solana
google googledrive googledocs googlesheets googlecalendar googlemeet gmail googlechrome googleanalytics googleads googlemaps firefox safari brave opera arc
dropbox box proton protonmail fastmail mailchimp hubspot salesforce zendesk intercom zapier make n8n ifttt calendly typeform
spotify applemusic soundcloud netflix hbo playstation steam epicgames nintendo unity unrealengine blender sketch framer canva
typescript javascript html5 css sass tailwindcss bootstrap jquery angular svelte solid astro nextdotjs nuxt remix gatsby vite webpack rollupdotjs esbuild babel eslint prettier jest vitest
cypress playwright storybook deno express nestjs fastify django flask fastapi rubyonrails ruby symfony spring dotnet elixir phoenixframework erlang haskell scala clojure lua perl r julia dart flutter
zig c cplusplus gnubash powershell ubuntu debian fedora archlinux redhat alpinelinux nixos freebsd raspberrypi arduino
jenkins circleci travisci bitbucket gitea codeberg argo istio consul nomad pulumi podman containerd rancher proxmox caddy apache apachekafka apachespark apacheairflow
snowflake databricks bigquery airbyte dbt looker metabase tableau postman insomnia swagger openapiinitiative auth0 okta clerk keycloak letsencrypt
heroku render flydotio hetzner ovh akamai fastly backblaze minio cockroachlabs planetscale neon turso prisma drizzle hasura appwrite firebase algolia meilisearch qdrant milvus
huggingface ollama langchain pytorch tensorflow nvidia intel amd perplexity mistralai googlegemini anthropic openrouter replicate
datocms contentful sanity strapi directus posthog plausibleanalytics mixpanel amplitude hotjar newrelic elastic kibana logstash splunk pagerduty
tesla toyota bmw ford airbnb uber lyft bookingdotcom tripadvisor starbucks mcdonalds nike adidas ikea dhl fedex ups wikipedia github apple""".split()
data = json.loads(next((simple / "data").glob("simple-icons.json")).read_text())
data = data if isinstance(data, list) else data["icons"]
def slug(t):
    if t.get("slug"): return t["slug"]
    s = t["title"].lower().replace("+", "plus").replace(".", "dot").replace("&", "and")
    return re.sub(r"[^a-z0-9]", "", s)
by = {slug(t): t for t in data}
gone = []
for key in dict.fromkeys(LOGOS):
    t, f = by.get(key), simple / "icons" / (key + ".svg")
    if key in had: continue
    if not t or not f.exists(): gone.append(key); continue
    path = re.search(r"<path d=\"([^\"]+)\"", f.read_text()).group(1)
    out.append("\t".join(["Logos", "logo-" + key, t["title"], key, t["hex"], '<path d="%s"/>' % path]))
(here / "assets/icons.txt").write_text("\n".join(out) + "\n")
print(len(seen), "icons,", sum(l.startswith("Logos") for l in out), "logos,", (here / "assets/icons.txt").stat().st_size // 1024, "KB")
print("not there:", " ".join(gone))
