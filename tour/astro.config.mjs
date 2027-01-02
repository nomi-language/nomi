// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import { unified } from '@astrojs/markdown-remark';
import rehypeShiki from './src/lib/rehype-shiki.mjs';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import examplesSidebar from './src/content/docs/examples/_sidebar.json' with { type: 'json' };

// The Specification group's items, written beside its pages by
// `nomi-docgen -spec` from docs/spec.md (scripts/build-tour-wasm.sh). The
// pages are gitignored, so a checkout that has not generated them builds
// without the group.
const specSidebarFile = new URL('./src/content/docs/spec/_sidebar.json', import.meta.url);
const specSidebar = existsSync(specSidebarFile) ? JSON.parse(readFileSync(specSidebarFile, 'utf8')) : null;

// The Writing Nomi group's items, written the same way by `nomi-docgen
// -style` from docs/style.md.
const writingSidebarFile = new URL('./src/content/docs/writing/_sidebar.json', import.meta.url);
const writingSidebar = existsSync(writingSidebarFile) ? JSON.parse(readFileSync(writingSidebarFile, 'utf8')) : null;

// The Tooling group's items, written the same way by `nomi-docgen -tooling`
// from docs/tooling.md.
const toolingSidebarFile = new URL('./src/content/docs/tooling/_sidebar.json', import.meta.url);
const toolingSidebar = existsSync(toolingSidebarFile) ? JSON.parse(readFileSync(toolingSidebarFile, 'utf8')) : null;

const referenceItems = [
	{ label: 'Standard Library', link: '/std/' },
	...[
		'actors',
		'add',
		'angle',
		'assertions',
		'averageable',
		'base64',
		'bits',
		'bitwise',
		'bool',
		'bytes',
		'bytes/cursor',
		'calendar',
		'canvas',
		'checksum',
		'cipher',
		'code_points',
		'collation',
		'comparable',
		'compiler',
		'compress',
		'concurrency',
		'contains',
		'convert',
		'csv',
		'currency',
		'debug',
		'decimal',
		'discrete',
		'display',
		'divide',
		'duration',
		'dynamic',
		'embed',
		'equatable',
		'float',
		'fs',
		'fs/testing',
		'hash',
		'hashable',
		'hex',
		'html',
		'http',
		'http/testing',
		'instant',
		'int',
		'io',
		'iter',
		'jobs',
		'jobs/testing',
		'json',
		'jwt',
		'key_exchange',
		'lists',
		'literals',
		'literals/testing',
		'locale',
		'localize',
		'log',
		'log/testing',
		'mail',
		'mail/testing',
		'maps',
		'matcher',
		'money',
		'multiply',
		'net',
		'option',
		'parse',
		'passwords',
		'path',
		'phrase',
		'picture',
		'pitch',
		'plural',
		'presence',
		'process',
		'process/testing',
		'productable',
		'random',
		'ranges',
		'regex',
		'remainder',
		'resources',
		'results',
		'reverse',
		'secret',
		'sessions',
		'sets',
		'signals',
		'signatures',
		'sound',
		'sql',
		'sql/testing',
		'startup',
		'steppable',
		'storage',
		'storage/testing',
		'streams',
		'strings',
		'structs',
		'subtract',
		'summable',
		'system',
		'tasks',
		'terminal',
		'testing',
		'timer',
		'tls',
		'toml',
		'type',
		'udp',
		'unit',
		'url',
		'uuid',
		'variants',
		'vectors',
		'wasm',
		'websocket',
		'xml',
	].map((name) => ({ label: `std::${name.replaceAll('/', '::')}`, link: `/std/${name}/` })),
];

// The public origin the site is served from. Starlight registers
// `@astrojs/sitemap` for us, and that integration *skips itself with only a
// build warning* when `site` is unset — which is why the deployed site had no
// `sitemap.xml`. It is also what makes canonical `<link rel="canonical">` and
// the sitemap's `<loc>` entries absolute.
//
// The tour is served at nomi-lang.org. Override it at build time to build for
// another origin, such as a preview deployment:
//
//   SITE_URL=https://example.org make deploy-tour
const site = process.env.SITE_URL || 'https://nomi-lang.org';

// withoutListHas removes Starlight's rule for spacing inside lists from its
// markdown.css. The rule selects a list by :has(> li > :not(...)), which
// nearly every element matches, so WebKit works out again which lists it
// selects for each element a script adds anywhere on the page: about 4 ms
// an element in Safari and every iPhone browser, and two minutes to show
// the book's finished game its highlighted code, with the page frozen.
// tour.css spaces lists with a rule that has no :has(). The build fails
// when the rule is not found, so that a Starlight that words it another
// way does not bring it back unseen.
const listHas = /\.sl-markdown-content\s+:is\(ol, ul\):has\(> li > :not\([^{]*\{[^}]*\}/;
const withoutListHas = {
	name: 'nomi-without-list-has',
	enforce: 'pre',
	transform(code, id) {
		if (!/@astrojs\/starlight\/(dist\/)?style\/markdown\.css/.test(id)) return null;
		if (!listHas.test(code)) throw new Error(`${id}: Starlight's list spacing rule was not found; see withoutListHas in astro.config.mjs`);
		return { code: code.replace(listHas, ''), map: null };
	},
};

// https://astro.build/config
export default defineConfig({
	site,
	vite: { plugins: [withoutListHas] },
	// Starlight's component styles are scoped with `:where(.astro-HASH)`,
	// which adds no specificity, so a rule in tour.css overrides a Starlight
	// rule of the same selector. Astro's default, attribute selectors, would
	// make those Starlight rules win.
	scopedStyleStrategy: 'where',
	// HTML-aware compression keeps the whitespace between Starlight's
	// elements, as the pages were built before. Astro's default, JSX rules,
	// removes it throughout Starlight's header, sidebar and footer.
	compressHTML: true,
	markdown: {
		// Code blocks arrive as plain <pre><code class="language-nomi">; our client
		// enhancer (/nomi/tour-client.mjs) highlights them (web-tree-sitter +
		// analyzer, matching Zed) and turns complete programs into run-on-type
		// editors. All served statically from public/nomi/ — no Vite/wasm bundling.
		syntaxHighlight: false,
		// The remark and rehype pipeline, since the site's code fences are
		// rewritten by a rehype plugin. The plugin's own text is part of the
		// config, so an edit to it clears the content layer's cache of
		// rendered pages, which Astro otherwise keys by each page's text alone.
		processor: unified({
			rehypePlugins: [[rehypeShiki, { source: createHash('sha256').update(readFileSync(new URL('./src/lib/rehype-shiki.mjs', import.meta.url))).digest('hex') }]],
		}),
	},
	integrations: [
		starlight({
			// `title` stays even though the wordmark replaces it visually. It is
			// the page <title>, the mobile menu label, and — verified in the built
			// HTML — the `sr-only` span Starlight puts inside the header link, so
			// the home link keeps an accessible name while the two <img>s are
			// correctly decorative with an empty alt.
			title: 'Nomi Lang',
			logo: {
				// TWO FILES IN src/assets/, which is where Starlight's own docs and
				// starter put a logo. `src/` rather than `public/` because Astro
				// content-hashes what it imports and fails the BUILD on a bad
				// path, where a `public/` URL would 404 silently at runtime — and
				// because a file under `public/` that is also imported gets
				// emitted twice, once verbatim and once hashed.
				//
				// Two files at all because Starlight renders the logo as an
				// <img>, and an <img>-loaded SVG is an isolated document: it
				// cannot read `currentColor` or this page's `data-theme`, so one
				// asset cannot follow the light/dark toggle. Starlight's
				// light/dark pair is the supported way to do it.
				//
				// nomi-wordmark.svg is the master, drawn against One Light — its
				// #242529 and #5b79e3 are exactly tour.css's light
				// `--sl-color-white` and `--sl-color-text-accent`.
				// nomi-wordmark-dark.svg is derived from it by remapping only
				// those two fills to their dark values; path data is identical.
				light: './src/assets/nomi-wordmark.svg',
				dark: './src/assets/nomi-wordmark-dark.svg',
				replacesTitle: true,
			},
			description: 'A guided, runnable introduction to the Nomi language.',
			social: [{ icon: 'github', label: 'GitHub', href: 'https://github.com/nomi-language/nomi' }],
			expressiveCode: false, // our client enhancer owns Nomi code blocks
			customCss: ['./src/styles/tour.css'],
			// Starlight's footer with the site's line under it, the license
			// and a few links, and its site title with the current release
			// beside it.
			components: {
				Footer: './src/components/Footer.astro',
				SiteTitle: './src/components/SiteTitle.astro',
			},
			head: [
				{ tag: 'script', attrs: { type: 'module', src: '/nomi/tour-client.mjs' } },
				// Each page shows the sidebar with only its own groups open. Starlight
				// would restore which groups were open on the last page, so this
				// drops that from what it stored, before the sidebar is read, and
				// keeps how far the sidebar was scrolled. If that leaves this
				// page's entry out of sight, it is scrolled to.
				{
					tag: 'script',
					content:
						"try{const k='sl-sidebar-state',s=JSON.parse(sessionStorage.getItem(k)||'0');" +
						"if(s){s.open=[];sessionStorage.setItem(k,JSON.stringify(s));}}catch{}" +
						"document.addEventListener('DOMContentLoaded',()=>{" +
						"const a=document.querySelector('#starlight__sidebar a[aria-current=\"page\"]')," +
						"p=document.getElementById('starlight__sidebar');if(!a||!p)return;" +
						"const r=a.getBoundingClientRect(),q=p.getBoundingClientRect();" +
						"if(r.top<q.top||r.bottom>q.bottom)a.scrollIntoView({block:'center'});});",
				},
			],
			sidebar: [
				// The language in order, in parts, and then what std and the
				// first-party packages do, a page a subject.
				{
					label: 'Language Tour',
					collapsed: true,
					items: [
						{ label: 'Introduction', link: '/tour/' },
						{
							label: 'Basics',
							collapsed: true,
							items: [
								{ label: 'Bindings & Expressions', link: '/tour/bindings-and-expressions/' },
								{ label: 'Functions & Lambdas', link: '/tour/functions-and-lambdas/' },
								{ label: 'Pipes', link: '/tour/pipes/' },
								{ label: 'Scalars & Strings', link: '/tour/scalars-and-strings/' },
								{ label: 'Collections', link: '/tour/collections/' },
								{ label: 'Iteration & Loops', link: '/tour/iteration-and-loops/' },
							],
						},
						{
							label: 'Types',
							collapsed: true,
							items: [
								{ label: 'Structs, Enums, Distinct Types', link: '/tour/structs-enums-distinct/' },
								{ label: 'Pattern Matching, Option & Result', link: '/tour/pattern-matching/' },
								{ label: 'Validated Types & Subtypes', link: '/tour/validated-types-and-subtypes/' },
								{ label: 'Generics', link: '/tour/generics/' },
								{ label: 'Interfaces & Dispatch', link: '/tour/interfaces-and-dispatch/' },
								{ label: 'Typed Literals', link: '/tour/typed-literals/' },
							],
						},
						{
							label: 'Programs',
							collapsed: true,
							items: [
								{ label: 'Testing', link: '/tour/testing/' },
								{ label: 'Modules & Imports', link: '/tour/modules-and-imports/' },
								{ label: 'Effects', link: '/tour/effects/' },
								{ label: 'Defer', link: '/tour/defer/' },
								{ label: 'App Fields', link: '/tour/app-fields/' },
								{ label: 'Generating Code', link: '/tour/generating-code/' },
								{ label: 'Building & Shipping', link: '/tour/building-and-shipping/' },
							],
						},
						{
							label: 'Concurrency',
							collapsed: true,
							items: [
								{ label: 'Tasks', link: '/tour/tasks/' },
								{ label: 'Shared State', link: '/tour/shared-state/' },
								{ label: 'Background Work', link: '/tour/background-work/' },
							],
						},
						// The last page on the language: what the pages before it rule out.
						{ label: 'No Runtime Errors', link: '/tour/runtime-failures/' },
						{
							label: 'Libraries',
							collapsed: true,
							items: [
								{ label: 'Input & Output', link: '/tour/input-and-output/' },
								{ label: 'Files', link: '/tour/files/' },
								{ label: 'Dates & Times', link: '/tour/dates-and-times/' },
								{ label: 'Money', link: '/tour/money/' },
								{ label: 'Locales & Formatting', link: '/tour/locales-and-formatting/' },
								{ label: 'Translating Text', link: '/tour/translating-text/' },
								{ label: 'JSON & Dynamic', link: '/tour/json-and-dynamic/' },
								{ label: 'HTTP', link: '/tour/http/' },
								{ label: 'Frontends', link: '/tour/frontends/' },
								{ label: 'Databases', link: '/tour/databases/' },
								{ label: 'Jobs', link: '/tour/jobs/' },
								{ label: 'Pictures, Animation & Sound', link: '/tour/pictures-animation-and-sound/' },
							],
						},
					],
				},
				// Short pages for someone who already writes another language.
				// Each item is the language alone, since the group says
				// "Coming from…"; the page titles keep the whole phrase.
				{
					label: 'Coming from…',
					collapsed: true,
					items: [
						{ label: 'Overview', link: '/coming-from/' },
						{ label: 'Rust', link: '/coming-from/rust/' },
						{ label: 'Go', link: '/coming-from/go/' },
						{ label: 'Elixir', link: '/coming-from/elixir/' },
						{ label: 'TypeScript', link: '/coming-from/typescript/' },
						{ label: 'Python', link: '/coming-from/python/' },
						{ label: 'Kotlin', link: '/coming-from/kotlin/' },
						{ label: 'Swift', link: '/coming-from/swift/' },
						{ label: 'Ruby', link: '/coming-from/ruby/' },
					],
				},
				// The book for someone who has never programmed: a chapter a
				// page, each with programs to run, change and predict, and
				// tasks checked in the page.
				{
					label: 'Learn Programming',
					collapsed: true,
					items: [
						{ label: 'About this book', link: '/book/' },
						{
							label: 'Part 1: Pictures',
							collapsed: true,
							items: [
								{ label: '1. A first picture', link: '/book/a-first-picture/' },
								{ label: '2. Color and place', link: '/book/color-and-place/' },
								{ label: '3. Many shapes', link: '/book/many-shapes/' },
								{ label: '4. Words', link: '/book/words/' },
								{ label: '5. Names', link: '/book/names/' },
								{ label: '6. Your own shapes', link: '/book/your-own-shapes/' },
								{ label: '7. Functions that use functions', link: '/book/functions-that-use-functions/' },
							],
						},
						{
							label: 'Part 2: Decisions and motion',
							collapsed: true,
							items: [
								{ label: '8. Time is a number', link: '/book/time-is-a-number/' },
								{ label: '9. Round and round', link: '/book/round-and-round/' },
								{ label: '10. Decisions', link: '/book/decisions/' },
								{ label: '11. And, or, not', link: '/book/and-or-not/' },
								{ label: '12. Checking your work', link: '/book/checking-your-work/' },
								{ label: '13. A thing with parts', link: '/book/a-thing-with-parts/' },
								{ label: '14. More than one file', link: '/book/more-than-one-file/' },
								{ label: '15. Remembering', link: '/book/remembering/' },
								{ label: '16. A small game', link: '/book/a-small-game/' },
								{ label: '17. Change the game', link: '/book/change-the-game/' },
							],
						},
						{
							label: 'Part 3: Data',
							collapsed: true,
							items: [
								{ label: '18. A list of crabs', link: '/book/a-list-of-crabs/' },
								{ label: '19. A function with no name', link: '/book/a-function-with-no-name/' },
								{ label: '20. Keeping some', link: '/book/keeping-some/' },
								{ label: '21. Boiling it down', link: '/book/boiling-it-down/' },
								{ label: '22. Lists from numbers', link: '/book/lists-from-numbers/' },
								{ label: '23. One of several kinds', link: '/book/one-of-several-kinds/' },
								{ label: '24. Text is data too', link: '/book/text-is-data-too/' },
								{ label: '25. A table', link: '/book/a-table/' },
							],
						},
						{
							label: 'Part 4: Fighting back',
							collapsed: true,
							items: [
								{ label: '26. Maybe nothing', link: '/book/maybe-nothing/' },
								{ label: '27. One shot, or none', link: '/book/one-shot-or-none/' },
								{ label: '28. Wave after wave', link: '/book/wave-after-wave/' },
								{ label: '29. It worked, or why not', link: '/book/it-worked-or-why-not/' },
								{ label: '30. A file of settings', link: '/book/a-file-of-settings/' },
								{ label: '31. Choosing tests', link: '/book/choosing-tests/' },
								{ label: '32. Types that rule things out', link: '/book/types-that-rule-things-out/' },
								{ label: '33. Finding the bug', link: '/book/finding-the-bug/' },
								{ label: '34. Money', link: '/book/money/' },
								{ label: '35. What you own', link: '/book/what-you-own/' },
							],
						},
						{
							label: 'Part 5: Finishing the game',
							collapsed: true,
							items: [
								{ label: '36. Making it feel alive', link: '/book/making-it-feel-alive/' },
								{ label: '37. What it sounds like', link: '/book/what-it-sounds-like/' },
								{ label: '38. A pointer, and a finger', link: '/book/a-pointer-and-a-finger/' },
								{ label: '39. A controller', link: '/book/a-controller/' },
								{ label: '40. A different game each time', link: '/book/a-different-game-each-time/' },
								{ label: 'The finished game', link: '/book/the-finished-game/' },
							],
						},
					],
				},
				// Generated by `nomi-docgen -examples` from tests/exercism, and
				// committed: the intro, then a group per subject.
				{
					label: 'Examples',
					collapsed: true,
					items: examplesSidebar,
				},
				// What a reader looks things up in.
				{
					label: 'Reference',
					collapsed: true,
					items: [
						// The rules most often written wrong, on one page: for any reader,
						// and first among what a reader looks things up in.
						{ label: 'Cheat Sheet', link: '/cheat-sheet/' },
						// Generated by `nomi-docgen -style` from docs/style.md: the
						// index, then a page per topic.
						...(writingSidebar ? [{ label: 'Writing Nomi', collapsed: true, items: writingSidebar }] : []),
						// Generated by `nomi-docgen` from the stdlib's /// doc comments.
						{
							label: 'Standard Library',
							collapsed: true,
							items: referenceItems,
						},
						// Generated by `nomi-docgen -tooling` from docs/tooling.md: the
						// index, then a page per section.
						...(toolingSidebar ? [{ label: 'Tooling', collapsed: true, items: toolingSidebar }] : []),
						// Generated by `nomi-docgen -spec` from docs/spec.md: the index,
						// then a page per numbered section.
						...(specSidebar ? [{ label: 'Specification', collapsed: true, items: specSidebar }] : []),
					],
				},
			],
		}),
	],
});
