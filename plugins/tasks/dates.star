# The dates and times of a task, as `YYYY-MM-DD` texts, which sort as the
# days they name: what `defer` hides, from which hour a task is open, and
# when a repeating task comes back.

DAY = 86400

# How many days each named horizon of `defer` lasts, counted from `reviewed`.
HORIZONS = {"not-today": 1, "not-this-week": 6, "soon": 20, "someday": 90}

WEEK = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]

def start(day):
    """The second the date `day` starts at in UTC, or None when it is no
    date."""
    return time.moment(day + "T00:00:00Z") if type(day) == "string" and len(day) == 10 else None

def plus(day, days):
    """The date `days` days after `day`, earlier when negative."""
    return time.date(start(day) + days * DAY)

def until(value, today):
    """The date a given `defer` ends: a horizon counted from `today`, and
    any other value as it is."""
    return plus(today, HORIZONS[value]) if value in HORIZONS else value

def defers(value):
    """Whether `value` is a `defer` this plugin reads: a horizon, a date or
    a moment."""
    return type(value) == "string" and (value in HORIZONS or (start(value) if len(value) == 10 else time.moment(value)) != None)

def deferred(body, clock):
    """Whether the task `body` is hidden now. A horizon counts from
    `reviewed`, and hides nothing without it; a date ends when the person's
    day starts."""
    defer = body.get("defer")
    if defer == None:
        return False
    if defer in HORIZONS:
        reviewed = body.get("reviewed")
        return reviewed != None and clock["today"] < plus(reviewed, HORIZONS[defer])
    if len(defer) == 10:
        return clock["today"] < defer
    return time.moment(clock["now"]) < time.moment(defer)

def ends(body, clock = None):
    """The date the `defer` of the task `body` ends, or None without one: a
    horizon counts from `reviewed` and never ends without it, and a moment
    ends on the person's date of it by `clock`, or on its date part
    without."""
    defer = body.get("defer")
    if defer == None:
        return None
    if defer in HORIZONS:
        reviewed = body.get("reviewed")
        return plus(reviewed, HORIZONS[defer]) if reviewed != None else None
    if len(defer) == 10 or clock == None:
        return defer[:10]
    hours, _, minutes = (clock["day_start"] or "00:00").partition(":")
    return time.date(time.moment(defer) + clock["utc_offset"] - int(hours) * 3600 - int(minutes) * 60)

def opened(hour, clock):
    """Whether `hour` of the person's day has come; an hour before the day
    starts is one after midnight."""
    if hour == None:
        return True
    midnight = start(clock["today"]) - clock["utc_offset"]
    hours, _, minutes = (clock["day_start"] or "00:00").partition(":")
    at = int(hour) * 3600
    if at < int(hours) * 3600 + int(minutes) * 60:
        at += DAY
    return time.moment(clock["now"]) >= midnight + at

def clamped(year, month, day):
    """The date `day` of the month, or the month's last day when it has
    fewer."""
    for each in range(day, 27, -1):
        text = "%s-%s-%s" % (padded(year, 4), padded(month, 2), padded(each, 2))
        if start(text) != None:
            return text
    return "%s-%s-%s" % (padded(year, 4), padded(month, 2), padded(min(day, 28), 2))

def padded(number, width):
    text = str(number)
    return "0" * (width - len(text)) + text

def following(rule, after):
    """The first date after `after` that the `repeat` rule `rule` names."""
    kind, _, value = rule.partition("-")
    # 1970-01-01 was a Thursday.
    weekday = (start(after) // DAY + 3) % 7
    if kind == "weekdays":
        return plus(after, {4: 3, 5: 2}.get(weekday, 1))
    if kind == "weekly":
        return plus(after, (WEEK.index(value) - weekday - 1) % 7 + 1)
    year, month = int(after[:4]), int(after[5:7])
    if kind == "monthly":
        near = clamped(year, month, int(value))
        return near if near > after else clamped(year + month // 12, month % 12 + 1, int(value))
    if kind == "annually":
        near = clamped(year, int(value[:2]), int(value[3:]))
        return near if near > after else clamped(year + 1, int(value[:2]), int(value[3:]))
    return plus(after, 1)

def comes_back(body, today):
    """The date the repeating task `body` is deferred to once it is done
    `today`. It counts from the date its `defer` ends, so a missed
    occurrence comes back, or from today without one; an `ephemeral` task
    never counts from a day before today."""
    ended = ends(body) or today
    if body.get("ephemeral") == True:
        ended = max(ended, today)
    return following(body["repeat"], ended)
