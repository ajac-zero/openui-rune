// The demo's OpenUI Lang program. This is plain model-style output: it
// only becomes UI by passing through `openui-lang` evaluation and the
// `openui-rune` renderer. No hand-built dashboard.

/// Main streamed program (chunked by the replay clock in the app).
pub const PROGRAM: &str = r##"
root = Stack([journey, planning, detailsModal], "column", "m")
journey = TravelJournal("Kyoto", "JAPAN   /   APRIL   /   FIVE NIGHTS", album)
album = ImageGallery([inari, grove, gold, market, evening])
inari = {src: "asset:kyoto/inari", title: "Fushimi Inari", alt: "Vermilion torii winding up the hill", caption: "Late afternoon", start: stopOne, middle: "16:00  Follow the vermilion gates", easy: "17:00  Kitsune udon near the station", detour: "17:30  Climb to the Yotsutsuji overlook", option: "Hilltop view"}
stopOne = CardHeader("14:30  Drop bags at Kyoto Station", "Follow the fox statues uphill. Where the gate tunnels fork, either path will bring you back to the same clearing.")
grove = {src: "asset:kyoto/bamboo", title: "Arashiyama", alt: "A path between tall green bamboo stalks", caption: "First light", start: stopTwo, middle: "09:00  Walk the garden at Tenryu-ji", easy: "10:30  Coffee beside the river", detour: "10:30  Cross the bridge to Iwatayama", option: "Monkey park"}
stopTwo = CardHeader("08:00  Enter the bamboo grove", "Listen for the stalks knocking together in the wind. Head back along the river before the lunch crowds arrive.")
gold = {src: "asset:kyoto/gold", title: "Kinkaku-ji", alt: "The Golden Pavilion reflected in the pond", caption: "Morning", start: stopThree, middle: "10:30  Tea in the temple grounds", easy: "11:30  Soba in a nearby noodle shop", detour: "11:30  Find the rock garden at Ryoan-ji", option: "Zen garden"}
stopThree = CardHeader("09:00  See the Golden Pavilion", "Pause at the first bend in the pond. On a still morning the pavilion appears twice, once in gold and once in water.")
market = {src: "asset:kyoto/market", title: "Nishiki Market", alt: "Pickles at Nishiki Market", caption: "Lunch", start: stopFour, middle: "11:30  Taste a rolled omelette", easy: "12:30  Settle in for a bowl of ramen", detour: "12:30  Browse the shops on Teramachi", option: "Arcades"}
stopFour = CardHeader("10:30  Try the yuzu pickles", "Start at the west end of the covered market. Eat at each stall, then follow the awnings east towards the shrine.")
evening = {src: "asset:kyoto/lanterns", title: "Gion", alt: "Paper lanterns on a Kyoto street at dusk", caption: "After dark", start: stopFive, middle: "18:30  Cross the bridge into Gion", easy: "19:00  A last bowl of soba", detour: "19:00  Lantern walk to Yasaka Shrine", option: "Lantern walk"}
stopFive = CardHeader("17:30  Walk along the Kamo River", "Watch the lights come on across the water. Cross into Gion at dusk and keep to the public streets.")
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
costs = Stack([budgetCard, hotelsCard, detailsButtons], "column", "m")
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
stopTwo = CardHeader("07:00  Enter the bamboo grove", "Earlier start · Go at 07:00 instead of 08:00 for a quieter walk. Listen for the bamboo knocking in the wind.")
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
