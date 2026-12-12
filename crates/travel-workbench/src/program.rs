// The demo's OpenUI Lang program. This is plain model-style output: it
// only becomes UI by passing through `openui-lang` evaluation and the
// `openui-rune` renderer. No hand-built dashboard.

/// Main streamed program (chunked by the replay clock in the app).
pub const PROGRAM: &str = r##"
$name = "Alex"
$email = ""
$travelers = "2"
$budget = [1800]
$interests = {temples: true, food: false, hikes: false}
$seating = {window: true, late: false}
$saved = false
$showDetails = false
trip = Query("trip_data", {}, {days: ["Day 1", "Day 2", "Day 3", "Day 4", "Day 5"], lodging: [120, 120, 110, 110, 95], food: [80, 95, 70, 88, 76], transit: [22, 18, 30, 15, 24], hotels: {name: ["Hotel Sakura Inn"], nightly: [128], walk: ["6 min"], breakfast: ["Included"]}, itin: [{day: "Day 1", title: "Arrive and Gion at dusk", detail: "Land at KIX, train to Kyoto Station, evening walk in Gion."}, {day: "Day 2", title: "Arashiyama bamboo grove", detail: "Early start to beat the crowds, river picnic lunch."}, {day: "Day 3", title: "Fushimi Inari at sunrise", detail: "Ten thousand torii gates before the heat, back streets of Higashiyama."}]})
root = Stack([introCard, prefsCard, budgetCard, hotelsCard, itinCard, detailsModal], "column", "m")
introCard = Card([CardHeader("Kyoto in spring · 5 nights", "Two travellers · mid-April · calm pace"), TextContent("A first travel plan, streamed in as a native interface — hotels, budget and preferences you can edit right now, while the stream is still arriving. Try typing in the form below.", "default")])
budgetCard = Card([CardHeader("Budget by day", "USD per traveller, from the trip_data query"), BarChart(trip.days, [lodgingSeries, foodSeries, transitSeries], null, "Day", "USD")])
lodgingSeries = Series("Lodging", trip.lodging)
foodSeries = Series("Food", trip.food)
transitSeries = Series("Transit + local", trip.transit)
hotelsCard = Card([CardHeader("Hotel comparison", "Same trip data as the chart"), Table([hotelNameCol, hotelNightlyCol, hotelWalkCol, hotelBreakfastCol])])
hotelNameCol = Col("Hotel", trip.hotels.name)
hotelNightlyCol = Col("Nightly (USD)", trip.hotels.nightly, "number")
hotelWalkCol = Col("Walk to Kyoto Stn", trip.hotels.walk)
hotelBreakfastCol = Col("Breakfast", trip.hotels.breakfast)
itinCard = Card([CardHeader("Itinerary highlights", "First three days"), itinList])
itinList = @Each(trip.itin, "d", Card([TextContent(d.day + " — " + d.title, "large-heavy"), TextContent(d.detail, "default")]))
prefsCard = Card([CardHeader("Your preferences", "Validated form — a model re-send will not erase what you type"), prefsForm, savedCallout, detailsButtons])
detailsButtons = Buttons([detailsBtn])
detailsBtn = Button("Trip details", Action([@Set($showDetails, true)]), "tertiary")
savedCallout = Callout("success", "Preferences saved", "Thanks — the host received your validated preferences.", $saved)
prefsForm = Form("prefs", saveButtons, [nameControl, emailControl, travelersControl, budgetControl, interestsControl, seatingControl])
nameControl = FormControl("Your name", nameInput, "Shown on the booking summary")
nameInput = Input("name", "e.g. Alex", null, {required: true, minLength: 2}, $name)
emailControl = FormControl("Email", emailInput, "We only use this for the itinerary link")
emailInput = Input("email", "you@example.com", "email", {required: true, email: true}, $email)
travelersControl = FormControl("Travellers", travelersSelect)
travelersSelect = Select("travelers", [selSolo, selTwo, selFamily], "How many travellers?", null, $travelers, "medium")
selSolo = SelectItem("1", "Just me")
selTwo = SelectItem("2", "Two travellers")
selFamily = SelectItem("4", "Family of four")
budgetControl = FormControl("Total budget (USD)", budgetSlider, "Drag the slider or use arrow keys while streaming — your value sticks")
budgetSlider = Slider("budget", "discrete", 800, 4000, 100, [1800], "Total budget", null, $budget)
interestsControl = FormControl("Interests", interestsCheck, "Pick at least one")
interestsCheck = CheckBoxGroup("interests", [cbTemples, cbFood, cbHikes], {required: true}, $interests)
cbTemples = CheckBoxItem("Temples and gardens", "Quiet mornings, shrines, bamboo groves", "temples", true)
cbFood = CheckBoxItem("Food markets", "Nishiki Market and back-street noodle shops", "food", false)
cbHikes = CheckBoxItem("Easy hikes", "Short trails with big views", "hikes", false)
seatingControl = FormControl("Seats", seatingSwitches)
seatingSwitches = SwitchGroup("seating", [swWindow, swLate], null, $seating)
swWindow = SwitchItem("Window seat", "For the flight in", "window", true)
swLate = SwitchItem("Late checkout", "Slow last morning", "late", false)
saveButtons = Buttons([saveBtn, clearBtn])
saveBtn = Button("Save preferences", Action([@Set($saved, true), @ToAssistant("Save travel preferences")]), "primary")
clearBtn = Button("Reset form", Action([@Reset($name, $email, $travelers, $budget, $interests, $seating, $saved)]), "secondary")
detailsModal = Modal("Trip details", $showDetails, [TextContent("Flights land 11:40 at KIX. Rail pass covers the airport express and city buses. Checkout is 11:00 on the last day.", "default"), modalButtons])
modalButtons = Buttons([modalCloseBtn])
modalCloseBtn = Button("Close", Action([@Set($showDetails, false)]), "secondary")
"##;

/// Incremental model-style edit applied after the stream completes:
/// changed statements only (merged by the runtime's edit merge).
pub const EDIT_PATCH: &str = r##"
introCard = Card([CardHeader("Kyoto in spring · 5 nights · updated", "Two travellers · mid-April · calm pace"), TextContent("Updated plan: cherry-blossom timing looks perfect this week, so Day 2 starts an hour earlier. Your edits below are untouched.", "default")])
editNote = Callout("info", "Model edit applied", "This banner and the new heading arrived as an incremental edit — statements you did not change were not resent.")
root = Stack([introCard, editNote, prefsCard, budgetCard, hotelsCard, itinCard, detailsModal], "column", "m")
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
        },
        "itin": [
            {"day": "Day 1", "title": "Arrive and Gion at dusk", "detail": "Land at KIX, train to Kyoto Station, evening walk in Gion."},
            {"day": "Day 2", "title": "Arashiyama bamboo grove", "detail": "Early start to beat the crowds, river picnic lunch."},
            {"day": "Day 3", "title": "Fushimi Inari at sunrise", "detail": "Ten thousand torii gates before the heat, back streets of Higashiyama."},
            {"day": "Day 4", "title": "Tea ceremony and Nishiki Market", "detail": "Morning tea ceremony, afternoon grazing through the market."},
            {"day": "Day 5", "title": "Slow morning, train home", "detail": "Late checkout, last call at the station bakery."}
        ]
    });
    Some(openui_lang::Value::from_json(&json))
}
