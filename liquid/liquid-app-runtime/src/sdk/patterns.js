const TOKEN = /'[^']*'|[a-zA-Z]\d?/g;
const swapped = (text, from, to) => text.replace(TOKEN, (token) => (token[0] === from ? to(token) : token));
const upper = (text, tokens) => text.replace(TOKEN, (token) => (tokens.includes(token) ? token.toUpperCase() : token));
const digitsBase = (place, sizes) => sizes.reduceRight(([rest, all], size) => [Math.floor(rest / size), [rest % size, ...all]], [place, []])[1];
const framed = (text, date, time) => (time && text.includes(time) ? text.replace(time, "¤").replace(date || "#", "#") : null);
const filled = (frame, date, time) => frame.replace(/[#¤]/g, (one) => (one === "#" ? date : time));

function like(place, all, key, name, alike) {
  for (let other = place - 1; other > 0; other--) {
    if (!all[other] || !alike(key(place), key(other))) continue;
    const found = all[other].match(TOKEN)?.find((token) => token[0] === name && token[1]);
    if (found) return found;
  }
  return null;
}

const dateKey = (place) => digitsBase(place, [4, 3, 6, 3]);
const timeKey = (place) => digitsBase(place, [3, 3, 3, 3, 3]);
const held = (one, other) => one.every((value, index) => (value > 0) === (other[index] > 0));

function reframed(others, all, dateOf, timeOf, place) {
  for (const other of others) {
    const frame = other > 0 && all[other] ? framed(all[other], dateOf(other), timeOf(other)) : null;
    if (frame) return filled(frame, dateOf(place), timeOf(place));
  }
  return null;
}

const GUESSES = {
  dates(place, all) {
    const [weekday, year, month, day] = dateKey(place);
    if (place === 0) return "";
    if (day === 2) return upper(all[place - 1], "d");
    if (year === 2) return upper(all[place - 18], "y");
    if (month === 2) return upper(all[place - 3], "m");
    if (weekday > 1 && place % 54) {
      const name = like(place, all, dateKey, "w", (one, other) => one[0] === other[0] && held(one.slice(3), other.slice(3))) ?? all[54 * weekday];
      return swapped(all[place - 54 * (weekday - 1)], "w", () => name);
    }
    if (month > 3 && place !== month * 3) {
      const name = like(place, all, dateKey, "n", (one, other) => one[2] === other[2] && held(one.slice(3), other.slice(3))) ?? all[month * 3];
      return swapped(all[place - 3 * (month - 3)], "n", () => name);
    }
    return weekday === 1 && place > 54 ? filled(all[55] ? framed(all[55], all[54], all[1]) ?? "#, ¤" : "#, ¤", all[54], all[place - 54]) : null;
  },
  times(place, all) {
    const [, , hour, minute, second] = timeKey(place);
    const cycle = Math.floor(place / 27);
    if (place % 27 === 0) return "";
    if (second === 2) return all[place - 1];
    if (minute === 2) return all[place - 3];
    if (hour === 2) return upper(all[place - 9], "hjkq");
    if (hour === 0 || (cycle > 0 && second === 0)) return cycle > 0 ? all[place % 27] : null;
    return minute > 0 && second > 0 ? all[place - 1].replace("I", "I:S") : null;
  },
  styles(place, all) {
    const [cycle, date, time] = digitsBase(place, [3, 5, 3]);
    if (place % 15 === 0) return "";
    if (time === 0 || date === 0) return cycle > 0 ? all[place % 15] : null;
    const others = [place % 15, place - 1, place - 3].filter((other) => other < place);
    return reframed(others, all, (one) => all[(Math.floor(one / 3) % 5) * 3], (one) => all[Math.floor(one / 15) * 15 + (one % 3)], place);
  },
  odd(place, all, own) {
    if (place % 27 === 0) return "";
    const key = timeKey(place);
    const earlier = Array.from({ length: place % 27 }, (_, index) => place - 1 - index);
    const alike = (other) => held(key.slice(2), timeKey(other).slice(2));
    const others = [...earlier.filter(alike), place - 27, place - 81, place - 1];
    return reframed(others, all, (one) => own.dates[54 * (Math.floor(one / 81) + 1)], (one) => own.times[one % 81], place);
  },
  joins(place, all) {
    if (place === 0) return "";
    const [weekday, year, month, day] = dateKey(place);
    if (day === 2 || year === 2 || month === 2) return all[place - (day === 2 ? 1 : year === 2 ? 18 : 3)];
    return weekday > 1 ? all[place - 54] : all[place - 1] || all[place - 2] || all[1] || null;
  },
};
const NO_TEXT = "0";

function unpacked(own) {
  for (const [name, guess] of Object.entries(GUESSES)) {
    const given = own[name];
    let all = null;
    Object.defineProperty(own, name, {
      get() {
        if (all !== null) return all;
        all = [];
        for (const [place, text] of given.entries()) all.push(text === "" ? guess(place, all, own) : text === NO_TEXT ? "" : text);
        return all;
      },
    });
  }
  return own;
}
