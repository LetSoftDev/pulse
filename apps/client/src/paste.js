// Reads files pasted into the message and hands them to Pulse as
// [name, size, base64 or null]. Rust sends the size limit first; a larger
// file is not read. Pasted text stays the text field's own business.
const limit = await dioxus.recv();

const base64 = (file) =>
  new Promise((resolve) => {
    const reader = new FileReader();
    reader.onload = () =>
      resolve(reader.result.slice(reader.result.indexOf(",") + 1));
    reader.onerror = () => resolve(null);
    reader.readAsDataURL(file);
  });

document.addEventListener("paste", async (event) => {
  const field =
    event.target instanceof Element && event.target.closest(".composer textarea");
  const files = [...(event.clipboardData?.files ?? [])];
  if (!field || files.length === 0) return;
  // A copied table or paragraph comes with a picture of itself.
  const text = event.clipboardData.getData("text/plain");
  if (text && files.every((file) => file.type.startsWith("image/"))) return;
  event.preventDefault();
  const read = [];
  for (const file of files) {
    const content = file.size > limit ? null : await base64(file);
    read.push([file.name, file.size, content]);
  }
  dioxus.send(read);
});

// The listener lives as long as the window.
await new Promise(() => {});
