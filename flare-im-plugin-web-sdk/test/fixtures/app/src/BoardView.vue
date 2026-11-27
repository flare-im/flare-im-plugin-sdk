<script setup lang="ts">
import { FlareEmptyState, FlareSkeleton, useFlareQuery } from "../../../../src/vue";

const { data, loading } = useFlareQuery<{ open: number }>("acme.poll.dash");
</script>

<template>
  <FlareSkeleton v-if="loading" :rows="2" />
  <FlareEmptyState v-else-if="!data" title="Nothing yet" />
  <p v-else class="count" :style="{ color: 'var(--flare-color-text-primary)' }">{{ data.open }}</p>
  <flare-tag tone="primary">board</flare-tag>
</template>

<style scoped>
.count {
  font-size: var(--flare-text-title-font-size);
}
</style>
