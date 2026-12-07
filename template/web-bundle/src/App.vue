<script setup lang="ts">
import { computed, ref } from "vue";
import {
  FlareButton,
  FlareEmptyState,
  FlareListRow,
  FlareSkeleton,
  useFlare,
  useFlareQuery,
} from "@flare-im/plugin-sdk-web/vue";

interface Notice {
  noticeId: string;
  title: string;
  publishedAt: string;
}

const { client, locale } = useFlare();
const { data, error, loading, refresh } = useFlareQuery<{ notices: Notice[] }>("example.notice.list");
const publishing = ref(false);
const zh = computed(() => locale.value.startsWith("zh"));

async function publish() {
  publishing.value = true;
  try {
    await client.plugin.command("example.notice.publish", { title: zh.value ? "新公告" : "New notice", body: "…" });
    await client.ui.toast(zh.value ? "已发布" : "Published", "success");
    await refresh();
  } catch {
    await client.ui.toast(zh.value ? "发布失败" : "Could not publish", "error");
  } finally {
    publishing.value = false;
  }
}
</script>

<template>
  <main class="page">
    <FlareSkeleton v-if="loading && !data" :rows="3" />
    <FlareEmptyState
      v-else-if="error"
      icon="error"
      :title="zh ? '加载失败' : 'Could not load'"
      :description="error.code"
    />
    <FlareEmptyState v-else-if="!data?.notices.length" :title="zh ? '暂无公告' : 'No notices yet'" />
    <section v-else class="list">
      <FlareListRow
        v-for="notice in data.notices"
        :key="notice.noticeId"
        :title="notice.title"
        :meta="new Date(notice.publishedAt).toLocaleDateString(locale)"
      />
    </section>
    <FlareButton variant="primary" block :loading="publishing" @click="publish">
      {{ zh ? "发布公告" : "Publish" }}
    </FlareButton>
  </main>
</template>
