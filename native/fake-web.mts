import { addEHentaiGallery, addFourChanThread, addNHentaiGallery, FakeWeb } from "../src/main/testing/fakeWeb.ts";
import { serveFakeWeb } from "../tests/support/fakeWebServer.ts";

/*
 * Stands in for the real sites while trying the native apps. Run it with
 * `node native/fake-web.mts` and start an app with the variable it prints. It
 * answers the addresses it prints, and nothing else, until it is stopped. The
 * one on ExHentai needs an account: 42 as ipb_member_id, and any ipb_pass_hash.
 */

const web = new FakeWeb();
const addresses = [
  addFourChanThread(web, { threadId: 1000, files: 30 }).pageUrl,
  addNHentaiGallery(web, { galleryId: 1000, pages: 30 }).pageUrl,
  addEHentaiGallery(web, { galleryId: 1000, pages: 30 }).pageUrl,
  addEHentaiGallery(web, { galleryId: 2000, pages: 30, exHentai: true }).pageUrl
];
// The forums, whose page signs in with the account at a click.
const signIn = `document.cookie = "ipb_member_id=42"; document.cookie = "ipb_pass_hash=abcdef"`;
web.route("https://forums.e-hentai.org/", () =>
  new Response(`<button onclick='${signIn}'>Sign in</button>`, { headers: { "Content-Type": "text/html" } })
);
const { port } = await serveFakeWeb(web);
console.log([`PIXVITTA_TEST_WEB_PORT=${port}`, ...addresses].join("\n"));
