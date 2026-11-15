// Answers of the mock host (`npm run dev`, then open /__flare/). Handlers run in Node and may
// call a lab Core instead of returning fixed data.
const notices = [{ noticeId: "n1", title: "Welcome", publishedAt: "2026-11-01T08:00:00Z" }];

export default {
  query: {
    "example.notice.list": async () => ({ notices }),
  },
  command: {
    "example.notice.publish": async ({ title }) => {
      const notice = { noticeId: `n${notices.length + 1}`, title, publishedAt: new Date().toISOString() };
      notices.unshift(notice);
      return { noticeId: notice.noticeId };
    },
  },
};
