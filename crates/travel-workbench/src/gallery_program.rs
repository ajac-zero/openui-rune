// The third demo scene's OpenUI Lang program: a component gallery.
// It exercises, in one deterministic keyless replay, the renderer
// features the travel and ops scenes do not show — Markdown links
// through the host allowlist, an EditableTable select column, radar
// and pie charts, an unlabeled ListItem action, embedded raster and
// SVG images, and the remaining chart/control/card components.
// Plain model-style output only, streamed through the same replay
// and SSE paths as the other scenes. The replay program embeds its
// PNG and SVG as data URIs, so the media renders with no server
// running; the fixture server's SSE variant swaps those two URIs
// for loopback URLs (see `gallery_fixture_url_program`).

/// Base64 payload of the fixture photo (`fixtures/test-photo.png`),
/// embedded in the replay program as a data URI.
#[allow(dead_code)]
pub const PHOTO_B64: &str = include_str!("gallery_photo_b64.txt");

/// Base64 payload of `gallery_vector.svg` (shapes only), embedded in
/// the replay program as a data URI.
#[allow(dead_code)]
pub const VECTOR_B64: &str = include_str!("gallery_vector_b64.txt");

// Keep the root and edit in statement order: inserting later sections above
// the scroll anchor makes follow-bottom fight the layout animation.
/// Main streamed program for the gallery scene (chunked by the
/// replay clock, selected with the header button, key `5`, or
/// `--program gallery`).
pub const GALLERY_PROGRAM: &str = concat!(
    r##"
$gallerySaved = false
$itemOpened = false
$showGalleryHelp = false
$layout = "grid"
$morning = false
$note = ""
$visitDate = "2026-04-15"
root = Stack([introCard, markdownCard, tableCard, chartsCard, moreChartsCard, mediaCard, moreMediaCard, listsCard, cardFamiliesCard, controlsCard, blocksCard, galleryModal], "column", "m")
introCard = Card([CardHeader("Gallery · renderer tour", "Features the travel and ops scenes do not show, in one deterministic replay"), introText, introTags, okTag, warnTag, introButtons])
introText = TextContent("Scroll down: Markdown links, an editable table, charts, media and controls — all native Rune widgets streamed in from OpenUI source. Click the list row in the table section and watch the callout appear.", "default")
introTags = TagBlock(["markdown", "charts", "tables"], "sm")
okTag = Tag("native", Icon("check"), "sm", "success")
warnTag = Tag("links gated", Icon("flame"), "sm", "warning")
introIconLine = IconText(Icon("star"), null, "sm", "Starred by the host", "Lucide glyphs render natively", false)
introButtons = Buttons([helpBtn])
helpBtn = Button("Gallery help", Action([@Set($showGalleryHelp, true)]), "tertiary")
markdownCard = Card([CardHeader("Markdown and links", "Click a link: the host allowlist decides, nothing auto-opens"), markdownBody, blockedCallout])
markdownBody = MarkDownRenderer("See [the guide](https://burnthechat.com/guide) on the allowlisted host, and [the blocked link](https://example.com/steal) off it. **Bold** text works too; the status line reports each click.", null)
blockedCallout = TextCallout("error", "example.com is blocked", "Non-allowlisted hosts are refused by host policy and never opened. Click the blocked link above and watch the status line.")
tableCard = Card([CardHeader("Editable table and list", "Select column writes back to state; Save shows the payload above the gallery"), galleryForm, itemCallout, gallerySavedCallout])
galleryForm = Form("gallery", galleryButtons, [galleryTable, galleryList])
galleryTable = EditableTable("picks", [{header: "City", type: "string"}, {header: "Tier", type: "select", options: [{value: "basic", label: "Basic"}, {value: "plus", label: "Plus"}, {value: "pro", label: "Pro"}]}, {header: "Nights", type: "number"}], [{id: "r1", values: ["Kyoto", "basic", 3]}, {id: "r2", values: ["Oslo", "plus", 2]}])
galleryList = ListBlock([pickItem, plainItem])
pickItem = ListItem("Open the Kyoto row", "No button label: the whole item is the target", null, null, Action([@Set($itemOpened, true), @ToAssistant("gallery list item opened")]))
plainItem = ListItem("Plain row", "No action: inert text")
itemCallout = Callout("info", "List item opened", "The unlabeled whole-item action ran and set this callout visible.", $itemOpened)
galleryButtons = Buttons([gallerySaveBtn])
gallerySaveBtn = Button("Save gallery picks", Action([@Set($gallerySaved, true), @ToAssistant("Save gallery picks")]), "primary")
gallerySavedCallout = Callout("success", "Gallery picks saved", "The status line shows the validated payload, including your select-column choice.", $gallerySaved)
chartsCard = Card([CardHeader("Radar and pies", "Vertex labels on the radar; plain, donut and Slice pies"), radarChart, plainPieLabel, plainPie, donutPieLabel, donutPie, slicePieLabel, slicePie])
radarChart = RadarChart(["Speed", "Cost", "Quality", "Risk"], [radarSeries])
radarSeries = Series("Plan A", [3, 4, 5, 2])
plainPieLabel = TextContent("Plain pie", "default")
plainPie = PieChart(["Flights", "Hotels", "Food"], [4, 3, 2], null, "flat")
donutPieLabel = TextContent("Donut pie", "default")
donutPie = PieChart(["Flights", "Hotels", "Food"], [4, 3, 2], "donut", null)
slicePieLabel = TextContent("Slice pie (values hold Slice elements)", "default")
slicePie = PieChart(["Flights", "Hotels", "Food"], [sliceFlights, sliceHotels, sliceFood], "donut", null)
sliceFlights = Slice("Flights", 4)
sliceHotels = Slice("Hotels", 3)
sliceFood = Slice("Food", 2)
moreChartsCard = Card([CardHeader("More charts", "One tab pane at a time"), moreTabs])
moreTabs = Tabs([tabArea, tabLine, tabHbar, tabScatter, tabRadial, tabStack])
tabArea = TabItem("area", "Area", [areaChart])
areaChart = AreaChart(["Mon", "Tue", "Wed", "Thu"], [areaSeries], "smooth", "Day", "USD", 160)
areaSeries = Series("Spend", [40, 65, 52, 80])
tabLine = TabItem("line", "Line", [lineChart])
lineChart = LineChart(["Mon", "Tue", "Wed", "Thu"], [lineSeries], "smooth", "Day", "USD", 160)
lineSeries = Series("Spend", [40, 65, 52, 80])
tabHbar = TabItem("hbar", "Bars", [hbarChart])
hbarChart = HorizontalBarChart(["Kyoto", "Oslo", "Lima"], [hbarSeries], null, "City", "Nights")
hbarSeries = Series("Nights", [3, 2, 4])
tabScatter = TabItem("scatter", "Scatter", [scatterChart])
scatterChart = ScatterChart([scatterData], "km", "minutes")
scatterData = ScatterSeries("Ride", [pt1, pt2, pt3])
pt1 = Point(1, 12)
pt2 = Point(3, 20)
pt3 = Point(5, 17)
tabRadial = TabItem("radial", "Radial", [radialChart])
radialChart = RadialChart(["CPU", "RAM", "Disk"], [70, 40, 55])
tabStack = TabItem("stack", "Stacked", [stackedChart])
stackedChart = SingleStackedBarChart(["2026"], [120, 80, 40])
mediaCard = Card([CardHeader("Media and icons", "Two sunsets, drawn in pixels and paths."), mediaPair, photoText])
mediaPair = Stack([pixelStudy, vectorStudy], "row", "m")
pixelStudy = Stack([pixelLabel, photoImg], "column", "s")
vectorStudy = Stack([vectorLabel, svgBlock], "column", "s")
pixelLabel = IconText(Icon("image"), "primary", "md", "Raster  /  PNG", "A dithered sky at dusk", true)
vectorLabel = IconText(Icon("pen-tool"), "warning", "md", "Vector  /  SVG", "Layered mountain silhouettes", true)
photoImg = Image("Dithered sunset", "data:image/png;base64,"##,
    include_str!("gallery_photo_b64.txt"),
    r##"")
svgBlock = ImageBlock("data:image/svg+xml;base64,"##,
    include_str!("gallery_vector_b64.txt"),
    r##"", "Sun setting behind three mountain ridges")
photoText = ImageText("data:image/png;base64,"##,
    include_str!("gallery_photo_b64.txt"),
    r##"", "Dithered sunset", "Sunset studies", "Both images travel with the document. No connection needed for replay.", true)
moreMediaCard = Card([CardHeader("Gallery and large image", "Embedded PNG and SVG, offline in replay; fixture URLs over SSE"), galleryImgs, largeText])
galleryImgs = ImageGallery(["data:image/png;base64,"##,
    include_str!("gallery_photo_b64.txt"),
    r##"", "data:image/svg+xml;base64,"##,
    include_str!("gallery_vector_b64.txt"),
    r##""])
largeText = ImageTextLarge("data:image/png;base64,"##,
    include_str!("gallery_photo_b64.txt"),
    r##"", "Dithered sunset", "Large image card", "The same PNG, enlarged to show the dither pattern.", false)
listsCard = Card([CardHeader("Entity list", "Key/value rows rendered from data"), entityRows])
entityRows = EntityList([{left: "Order #4821", right: "$84.50"}, {left: "Receipt", right: "RF-4821-001"}, {left: "Checkout peak", right: "231 ms at 14:35"}])
cardFamiliesCard = Card([CardHeader("Card families", "Overview, composite and visual card blocks"), overviewBlock, compositeBlock, visualBlock])
overviewBlock = OverviewCardBlock([overviewItem], "column", true, null, "m")
overviewItem = OverviewCardItem("ov1", checkoutLabel, checkoutPeak)
checkoutLabel = TextContent("Checkout p95", "default")
checkoutPeak = TextContent("231 ms peak at 14:35", "small")
compositeBlock = CompositeCardBlock([compositeItem], "column", true, Action([@Set($itemOpened, true), @ToAssistant("composite card opened")]), "m")
compositeItem = CompositeCardItem("comp1", slaHeading, [slaDetail], {price: slaPrice, button: slaAction})
slaHeading = TextContent("Northwind SLA", "default")
slaDetail = TextContent("Retry cap and deletion deadline pinned in section 9.", "default")
slaPrice = TextContent("$84.50", "default")
slaAction = Button("Open list callout", Action([@Set($itemOpened, true)]), "secondary")
visualBlock = VisualCardBlock([visualItem], "column", true, null, "m")
visualItem = VisualCardItem(TextContent("Kyoto nights", "default"), "vis1", "data:image/svg+xml;base64,"##,
    include_str!("gallery_vector_b64.txt"),
    r##"", Tag("offline SVG", Icon("check"), "md", "success"), "Sunset over mountain ridges")
controlsCard = Card([CardHeader("More controls", "Radio, chips, option cards, a text area, a date picker and an icon button"), layoutLabel, layoutRadio, extrasChips, planCards, noteArea, visitLabel, visitPicker, starBtn])
layoutLabel = Label("Layout")
layoutRadio = RadioGroup("layout", [radioGrid, radioList], "grid", null, $layout)
radioGrid = RadioItem("Grid", "Cards in columns", "grid")
radioList = RadioItem("List", "Cards in rows", "list")
extrasChips = Chips("extras", "multiple", [chipWifi, chipCoffee], null, "wifi")
chipWifi = ChipItem("wifi", "Wi-Fi", null, false)
chipCoffee = ChipItem("coffee", "Coffee", null, false)
planCards = OptionCards("plan", "single", [planBasic, planPro], null, "basic")
planBasic = OptionCard("basic", "Basic", "One traveller", null, false)
planPro = OptionCard("pro", "Pro", "Priority support", null, false)
noteArea = TextArea("note", "Add a gallery note", 2, null, $note)
visitLabel = Label("Visit date")
visitPicker = DatePicker("visitDate", null, null, $visitDate)
starBtn = IconButton("starred", Icon("star"), Action([@Set($itemOpened, true)]), "primary", "md", "circle")
blocksCard = Card([CardHeader("Text, steps, carousel and card blocks", "Headings, code, steps, paging cards and more callouts"), inlineHead, bodyText, boldLine, codeSample, blockSep, tourSteps, tourCarousel, tourAccordion, snippetBlock, contextBlock, infoCallout])
inlineHead = InlineHeader("Inline header", "A heading with a description, rendered natively")
bodyText = Text("body", "Plain Text component value", "with a subtext", null, "sm")
boldLine = BoldText("body", "BoldText value", null, null, "sm")
codeSample = CodeBlock("rust", "fn greet() { println!(\"hi\"); }")
blockSep = Separator("horizontal", true)
tourSteps = Steps([stepPick, stepSave])
stepPick = StepsItem("Pick", "Choose a tier in the table above")
stepSave = StepsItem("Save", "Press Save gallery picks; the summary appears above")
tourCarousel = Carousel([[carPage1], [carPage2]])
carPage1 = TextContent("Carousel page one — pies are above", "default")
carPage2 = TextContent("Carousel page two — tabs hide their inactive panes", "default")
tourAccordion = Accordion([tourAccItem])
tourAccItem = AccordionItem("about", "About this gallery", [TextContent("Every widget on this page arrived as OpenUI source and rendered as native Rune elements.", "default")])
snippetBlock = SnippetCardBlock([snippetItem], "column", true, Action([@Set($morning, !$morning)]), "m")
snippetItem = SnippetCardItem("s1", snippetLine, snippetAction)
snippetLine = IconText(Icon("map-pin"), "primary", "lg", "Snippet  /  Kyoto walks", "Select a different walk to update the photo and route below.", true)
snippetAction = Tag($morning ? "Show evening walk" : "Show morning walk", Icon("repeat"), "sm", "info")
contextBlock = ContextCardBlock([contextItem], "column", true, null, "m")
contextItem = ContextCardItem("c1", $morning ? "Context  /  Arashiyama at dawn" : "Context  /  Gion at dusk", $morning ? "07:00   Walk beneath the bamboo before the crowds arrive. Stop by the river for coffee." : "17:30   Follow the Kamo River south, then cross the bridge as the lanterns light up.", $morning ? "#143d36" : "#352638", $morning ? "asset:kyoto/bamboo" : "asset:kyoto/lanterns", $morning ? "Bamboo grove at first light" : "Lanterns at dusk")
infoCallout = Callout("info", "Gallery note", "Callout variants render in success, info, warning and error styles across this page.")
galleryModal = Modal("Gallery help", $showGalleryHelp, [TextContent("This modal, the table, the charts and the markdown links all arrived as one streamed OpenUI document. Links never auto-open: the host allowlist records the click above the gallery.", "default"), galleryModalButtons])
galleryModalButtons = Buttons([galleryModalClose])
galleryModalClose = Button("Close", Action([@Set($showGalleryHelp, false)]), "secondary")
"##
);

/// The gallery program with its embedded media swapped for fixture
/// URLs. Only the fixture server's SSE route serves this variant;
/// the replay, the raw route and the bundled app all stream the
/// embedded-data-URI program above so media works with no server.
#[allow(dead_code)]
pub fn gallery_fixture_url_program() -> String {
    GALLERY_PROGRAM
        .replace(
            &format!("data:image/png;base64,{PHOTO_B64}"),
            "http://127.0.0.1:18765/img.png",
        )
        .replace(
            &format!("data:image/svg+xml;base64,{VECTOR_B64}"),
            "http://127.0.0.1:18765/vec.svg",
        )
}

/// Incremental model-style edit applied after the gallery stream
/// completes (changed statements only, merged by the runtime).
pub const GALLERY_EDIT_PATCH: &str = r##"
introCard = Card([CardHeader("Gallery · renderer tour · updated", "Features the travel and ops scenes do not show, in one deterministic replay"), introText, introTags, okTag, warnTag, introButtons])
editNote = Callout("warning", "Model edit applied", "This banner and the new heading arrived as an incremental edit. Your drafts stay yours — keep editing the table, note or date above.")
root = Stack([introCard, editNote, markdownCard, tableCard, chartsCard, moreChartsCard, mediaCard, moreMediaCard, listsCard, cardFamiliesCard, controlsCard, blocksCard, galleryModal], "column", "m")
"##;
