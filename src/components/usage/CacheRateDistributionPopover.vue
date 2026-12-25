<template>
  <el-popover
    v-if="accountId"
    :trigger="['hover', 'focus']"
    placement="top"
    :width="360"
    :title="'有效缓存率分布'"
    @show="load"
  >
    <template #reference>
      <button type="button" class="cache-distribution-trigger" aria-label="查看缓存率分布">
        <el-icon><QuestionFilled /></el-icon>
      </button>
    </template>
    <div class="cache-distribution">
      <el-radio-group v-model="range" size="small" class="range-options" @change="load">
        <el-radio-button :value="7">7 天内</el-radio-button>
        <el-radio-button :value="15">15 天内</el-radio-button>
        <el-radio-button :value="30">30 天内</el-radio-button>
        <el-radio-button :value="undefined">全部</el-radio-button>
      </el-radio-group>
      <div v-if="loading" class="empty">加载中…</div>
      <div v-else-if="error" class="empty">{{ error }}</div>
      <template v-else>
        <div class="chart" aria-label="缓存率分布柱状图">
          <div v-for="(item, index) in bars" :key="item.label" class="bar-group">
            <div class="bar-value">{{ item.count }}</div>
            <div class="bar-track"><div class="bar" :style="{ height: `${item.height}%` }" /></div>
            <div class="bar-label">{{ item.label }}</div>
          </div>
        </div>
        <p class="note">仅统计真实流式请求、总输入大于 6000 Token 且缓存率有效的数据。</p>
      </template>
    </div>
  </el-popover>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import { QuestionFilled } from '@element-plus/icons-vue';
import { usageApi } from '../../api/usage';

const props = defineProps<{ accountId?: string }>();
const loading = ref(false);
const error = ref('');
const labels = ref<string[]>([]);
const counts = ref<number[]>([]);
const range = ref<number | undefined>(7);
const bars = computed(() => {
  const max = Math.max(1, ...counts.value);
  return labels.value.map((label, index) => {
    const count = counts.value[index] ?? 0;
    return { label, count, height: count ? Math.max(8, (count / max) * 100) : 0 };
  });
});
const accountId = computed(() => props.accountId);
const load = async () => {
  if (!accountId.value) return;
  loading.value = true;
  error.value = '';
  try {
    const result = await usageApi.cacheRateDistribution(accountId.value, range.value);
    labels.value = result.labels;
    counts.value = result.counts;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : '加载失败';
  } finally {
    loading.value = false;
  }
};
</script>

<style scoped>
.cache-distribution-trigger {
  border: 0;
  background: transparent;
  color: var(--el-text-color-secondary);
  padding: 2px;
  cursor: pointer;
}
.cache-distribution {
  font-size: 12px;
}
.range-options {
  display: flex;
  margin-bottom: 10px;
}
.range-options :deep(.el-radio-button__inner) {
  padding: 5px 8px;
}
.chart {
  display: flex;
  align-items: end;
  gap: 10px;
  height: 150px;
}
.bar-group {
  flex: 1;
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: end;
  gap: 3px;
}
.bar-value {
  color: var(--el-text-color-regular);
}
.bar-track {
  width: 100%;
  height: 105px;
  display: flex;
  align-items: end;
  background: var(--el-fill-color-light);
  border-radius: 3px 3px 0 0;
}
.bar {
  width: 100%;
  background: var(--el-color-primary);
  border-radius: 3px 3px 0 0;
  transition: height 0.2s ease;
}
.bar-label {
  white-space: nowrap;
  transform: scale(0.82);
  transform-origin: top center;
}
.note,
.empty {
  margin: 10px 0 0;
  color: var(--el-text-color-secondary);
  line-height: 1.5;
}
</style>
