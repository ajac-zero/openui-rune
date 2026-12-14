// The demo's OpenUI Lang program. This is plain model-style output: it
// only becomes UI by passing through `openui-lang` evaluation and the
// `openui-rune` renderer. No hand-built dashboard.

/// Main streamed program (chunked by the replay clock in the app).
pub const PROGRAM: &str = r##"
root = Stack([journey, planning, detailsModal], "column", "m")
journey = Stack([introCard, itinerary], "row", "m")
introCard = Card([CardHeader("Kyoto in spring", "JAPAN   /   5 NIGHTS   /   MID-APRIL"), album])
itinerary = Card([CardHeader("The route", "Five days out, one morning to fly home"), stopOne, stopTwo, stopThree, stopFour, stopFive, detailsButtons])
stopOne = CardHeader("01    Fushimi Inari", "Drop your bags near Kyoto Station. Walk the lower shrine gates before dinner.")
stopTwo = CardHeader("02    Arashiyama", "Start at 08:00 in the bamboo grove, then follow the river to Togetsukyo Bridge.")
inari = {src: "asset:kyoto/inari", alt: "Vermilion torii winding up the hill", caption: "01   /   Fushimi Inari   ·   Late afternoon"}
grove = {src: "asset:kyoto/bamboo", alt: "A path between tall green bamboo stalks", caption: "02   /   Arashiyama   ·   First light"}
gold = {src: "asset:kyoto/gold", alt: "The Golden Pavilion reflected in the pond", caption: "03   /   Kinkaku-ji   ·   Morning"}
market = {src: "asset:kyoto/market", alt: "A pickle stall at Nishiki Market", caption: "04   /   Nishiki Market   ·   Lunch"}
evening = {src: "asset:kyoto/lanterns", alt: "Paper lanterns on a Kyoto street at dusk", caption: "05   /   Kyoto after dark   ·   Dusk"}
album = ImageGallery([inari, grove, gold, market, evening])
stopThree = CardHeader("03    The Golden Pavilion", "Circle the pond at Kinkaku-ji. Leave time for the rock garden at Ryoan-ji.")
stopFour = CardHeader("04    Nishiki Market", "Try yuzu pickles and a rolled omelette. Spend the afternoon in a tea house.")
stopFive = CardHeader("05    Gion at dusk", "Walk the Kamo River at sunset, then cross into Gion for a final bowl of soba.")
$name = "Alex"
$email = ""
$travelers = "2"
$budget = [1800]
$interests = {temples: true, food: false, hikes: false}
$seating = {window: true, late: false}
$saved = false
$showDetails = false
detailsButtons = Buttons([detailsBtn])
detailsBtn = Button("Trip details", Action([@Set($showDetails, true)]), "tertiary")
planning = Stack([prefsCard, costs], "row", "m")
costs = Stack([budgetCard, hotelsCard], "column", "m")
prefsCard = Card([CardHeader("Your preferences", "Set your party size, budget and interests."), prefsForm, savedCallout])
savedCallout = Callout("success", "Preferences saved", "Your choices are saved for this demo.", $saved)
prefsForm = Form("prefs", saveButtons, [nameControl, emailControl, travelersControl, budgetControl, interestsControl, seatingControl])
nameControl = FormControl("Your name", nameInput, "For your trip summary")
nameInput = Input("name", "e.g. Alex", null, {required: true, minLength: 2}, $name)
emailControl = FormControl("Email", emailInput, "Demo only · no email will be sent")
emailInput = Input("email", "you@example.com", "email", {required: true, email: true}, $email)
travelersControl = FormControl("Travellers", travelersSelect)
travelersSelect = Select("travelers", [selSolo, selTwo, selFamily], "How many travellers?", null, $travelers, "medium")
selSolo = SelectItem("1", "Just me")
selTwo = SelectItem("2", "Two travellers")
selFamily = SelectItem("4", "Family of four")
budgetControl = FormControl("Total budget (USD)", budgetSlider, "For the whole party, excluding flights")
budgetSlider = Slider("budget", "discrete", 800, 4000, 100, [1800], "Total budget", null, $budget)
interestsControl = FormControl("Interests", interestsCheck, "Pick at least one")
interestsCheck = CheckBoxGroup("interests", [cbTemples, cbFood, cbHikes], {required: true}, $interests)
cbTemples = CheckBoxItem("Temples and gardens", "Quiet mornings, shrines, bamboo groves", "temples", true)
cbFood = CheckBoxItem("Food markets", "Nishiki Market and back-street noodle shops", "food", false)
cbHikes = CheckBoxItem("Easy hikes", "Short trails with big views", "hikes", false)
seatingControl = FormControl("Extras", seatingSwitches)
seatingSwitches = SwitchGroup("seating", [swWindow, swLate], null, $seating)
swWindow = SwitchItem("Window seat", "For the flight in", "window", true)
swLate = SwitchItem("Late checkout", "Slow last morning", "late", false)
saveButtons = Buttons([saveBtn, clearBtn])
saveBtn = Button("Save preferences", Action([@Set($saved, true), @ToAssistant("Save travel preferences")]), "primary")
clearBtn = Button("Reset form", Action([@Reset($name, $email, $travelers, $budget, $interests, $seating, $saved)]), "secondary")
trip = Query("trip_data", {}, {days: ["Day 1", "Day 2", "Day 3", "Day 4", "Day 5"], lodging: [120, 120, 110, 110, 95], food: [80, 95, 70, 88, 76], transit: [22, 18, 30, 15, 24], hotels: {name: ["Hotel Sakura Inn"], nightly: [128], walk: ["6 min"], breakfast: ["Included"]}})
budgetCard = Card([CardHeader("Budget by day", "Estimated USD per day · before flights"), BarChart(trip.days, [lodgingSeries, foodSeries, transitSeries], null, "Day", "USD")])
lodgingSeries = Series("Lodging", trip.lodging)
foodSeries = Series("Food", trip.food)
transitSeries = Series("Transit + local", trip.transit)
hotelsCard = Card([CardHeader("Where to stay", "Sample nightly rates near Kyoto Station"), Table([hotelNameCol, hotelNightlyCol, hotelWalkCol, hotelBreakfastCol])])
hotelNameCol = Col("Hotel", trip.hotels.name)
hotelNightlyCol = Col("Nightly (USD)", trip.hotels.nightly, "number")
hotelWalkCol = Col("Walk to Kyoto Stn", trip.hotels.walk)
hotelBreakfastCol = Col("Breakfast", trip.hotels.breakfast)
detailsModal = Modal("Trip details", $showDetails, [TextContent("Arrive at Kansai Airport at 11:40 and take the train to Kyoto Station. Stay nearby for five nights. Day 6 · Check out by 11:00 and allow time for the return train.", "default"), modalButtons])
modalButtons = Buttons([modalCloseBtn])
modalCloseBtn = Button("Close", Action([@Set($showDetails, false)]), "secondary")
"##;

/// Incremental model-style edit applied after the stream completes:
/// changed statements only (merged by the runtime's edit merge).
pub const EDIT_PATCH: &str = r##"
stopTwo = CardHeader("02    Arashiyama   ·   Earlier start", "Head to the grove at 07:00 instead of 08:00 for a quieter walk. Have breakfast by the river.")
"##;

/// Deterministic host-side answer for the `trip_data` query (stands in for
/// a real tool call; the replay never touches a network or a model API).
#[allow(dead_code)]
pub fn trip_tool(tool: &str, _args: &openui_lang::Value) -> Option<openui_lang::Value> {
    if tool != "trip_data" {
        return None;
    }
    let json = serde_json::json!({
        "days": ["Day 1", "Day 2", "Day 3", "Day 4", "Day 5"],
        "lodging": [120, 120, 110, 110, 95],
        "food": [80, 95, 70, 88, 76],
        "transit": [22, 18, 30, 15, 24],
        "hotels": {
            "name": ["Hotel Sakura Inn", "Garden Court Kyoto", "Station Stay Annex"],
            "nightly": [128, 186, 89],
            "walk": ["6 min", "3 min", "2 min"],
            "breakfast": ["Included", "Included", "Extra"]
        }
    });
    Some(openui_lang::Value::from_json(&json))
}
