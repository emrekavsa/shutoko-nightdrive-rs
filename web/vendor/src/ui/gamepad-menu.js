/** Handles focus navigation and menu actions from a gamepad. */
export function createGamepadMenuController({ getMode, ui, isLoading, start, resume, closeSettings }) {
  let previousDirection = 0;
  let repeatAt = 0;

  function handle(pad, time) {
    const mode = getMode();
    const panel = mode === "menu" ? ui.menu
      : mode === "paused" ? ui["pause-panel"]
      : mode === "settings" ? ui["settings-panel"] : null;
    const direction = pad?.menuY || (pad?.menuX ?? 0) * 2;
    if (!pad || !panel || !isLoading() || !direction) previousDirection = 0;
    if (!pad || !panel || !isLoading()) return;

    if (pad.back || pad.pause) {
      if (mode === "paused") resume();
      else if (mode === "settings") closeSettings();
      else if (pad.pause) start({ fromGamepad: true });
      return;
    }

    const shouldMove = direction && (direction !== previousDirection || time >= repeatAt);
    if (!pad.confirm && !shouldMove) return;
    document.body.classList.add("gamepad-navigation");

    const items = Array.from(panel.querySelectorAll("button:not(:disabled), input:not(:disabled), select:not(:disabled), a[href], summary"))
      .filter((item) => item.getClientRects().length > 0);
    if (!items.length) return;

    const index = Math.max(0, items.indexOf(document.activeElement));
    const selected = items[index];
    if (pad.confirm) {
      selected.focus();
      if (selected.id === "start" || selected.id === "restart") start({ fromGamepad: true });
      else if (selected.type !== "range") selected.click();
      return;
    }

    repeatAt = time + (direction === previousDirection ? 130 : 350);
    previousDirection = direction;
    if (!pad.menuY && selected.type === "range") {
      selected.focus();
      if (pad.menuX > 0) selected.stepUp(5);
      else selected.stepDown(5);
      selected.dispatchEvent(new Event("input", { bubbles: true }));
    } else {
      items[(index + Math.sign(direction) + items.length) % items.length].focus();
    }
  }

  function reset() {
    previousDirection = 0;
    repeatAt = 0;
  }

  return { handle, reset };
}
