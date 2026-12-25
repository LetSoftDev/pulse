// Reads files pasted into the message and hands them to Pulse as
// [conversation, [[name, size, base64 or null], ...]]. Rust sends the size limit first; a larger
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
  // Now: by the time the files are read, another one may be open.
  const conversation = field && field.closest("[data-conversation]")?.dataset.conversation;
  const files = [...(event.clipboardData?.files ?? [])];
  if (!conversation || field.readOnly || files.length === 0) return;
  // A copied table or paragraph comes with a picture of itself; a picture
  // copied from a web page comes with its address.
  const text = event.clipboardData.getData("text/plain");
  const address = /^https?:\/\/\S+$/.test(text.trim());
  if (text && !address && files.every((file) => file.type.startsWith("image/"))) return;
  event.preventDefault();
  const read = [];
  for (const file of files) {
    const content = file.size > limit ? null : await base64(file);
    read.push([file.name, file.size, content]);
  }
  dioxus.send([conversation, read]);
});

// The listener lives as long as the window.
await new Promise(() => {});
