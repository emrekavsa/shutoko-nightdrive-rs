export function makePopupDraggable(app, header) {
  let drag = null;
  header.addEventListener("pointerdown", event => {
    if (drag || event.button !== 0 || event.target.closest("button")) return;
    const rect = app.getBoundingClientRect();
    drag = {
      pointerId: event.pointerId,
      offsetX: event.clientX - rect.left,
      offsetY: event.clientY - rect.top,
    };
    app.style.left = `${rect.left}px`;
    app.style.top = `${rect.top}px`;
    app.style.transform = "none";
    header.setPointerCapture(event.pointerId);
  });
  header.addEventListener("pointermove", event => {
    if (!drag || event.pointerId !== drag.pointerId) return;
    if (app.hidden || !header.hasPointerCapture(event.pointerId)) {
      drag = null;
      return;
    }
    const rect = app.getBoundingClientRect();
    const left = Math.max(0, Math.min(event.clientX - drag.offsetX, innerWidth - rect.width));
    const top = Math.max(0, Math.min(event.clientY - drag.offsetY, innerHeight - rect.height));
    app.style.left = `${left}px`;
    app.style.top = `${top}px`;
  });
  for (const event of ["pointerup", "pointercancel", "lostpointercapture"]) {
    header.addEventListener(event, pointerEvent => {
      if (pointerEvent.pointerId === drag?.pointerId) drag = null;
    });
  }
}
