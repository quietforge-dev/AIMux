<template>
  <span class="cache-rate-cell">
    {{ formatMetricRate(account.cache_rate) }}
    <el-popover
      v-if="prices"
      :trigger="['hover', 'focus']"
      placement="top"
      :width="350"
      :popper-style="{ maxWidth: 'calc(100vw - 24px)' }"
      :persistent="false"
      title="倍率与缓存率估算"
    >
      <template #reference>
        <button type="button" class="estimate-trigger" aria-label="查看倍率与缓存率估算">
          <el-icon><QuestionFilled /></el-icon>
        </button>
      </template>
      <div v-if="estimate" class="estimate-panel">
        <p>
          当前倍率 {{ account.multiplier.toFixed(2) }}，今日缓存率
          {{ formatMetricRate(account.cache_rate) }}，输出占总输入
          {{ formatMetricRate(estimate.output_input_ratio) }}。
        </p>
        <p class="estimate-note">
          每百万 Token 参考价（美元）<br />
          普通输入 ${{ prices.input_per_million.toFixed(2) }} · 缓存读 ${{
            prices.cached_input_per_million.toFixed(2)
          }}
          · 输出 ${{ prices.output_per_million.toFixed(2) }}
        </p>
        <p>当前成本约 ${{ estimate.current_cost_per_million.toFixed(4) }}／百万总输入</p>
        <table class="estimate-table">
          <thead>
            <tr>
              <th scope="col">目标倍率</th>
              <th scope="col">打平所需缓存率</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="target in estimate.target_multipliers" :key="target.multiplier">
              <td>
                {{ target.multiplier.toFixed(2) }}
                <span v-if="target.hypothetical" class="estimate-note">（假设）</span>
              </td>
              <td>
                {{
                  target.required_cache_rate == null
                    ? '100% 缓存仍更贵'
                    : formatMetricRate(target.required_cache_rate)
                }}
              </td>
            </tr>
          </tbody>
        </table>
        <p class="estimate-note">
          按今日输出占比估算，各项 Token 费用相加后乘倍率，缓存写入按普通输入计。
        </p>
      </div>
      <span v-else>今日暂无有效输入和缓存率数据可用于估算。</span>
    </el-popover>
  </span>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { QuestionFilled } from '@element-plus/icons-vue';
import type { CacheRateReferencePrices, StatisticsAccountToday } from '../../api/usage';
import { formatMetricRate } from '../../utils/accountMetrics';

const props = defineProps<{
  account: StatisticsAccountToday;
  prices?: CacheRateReferencePrices;
}>();
const estimate = computed(() => props.account.cache_rate_estimate);
</script>

<style scoped>
.cache-rate-cell {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}

.estimate-trigger {
  display: inline-flex;
  padding: 2px;
  border: 0;
  background: transparent;
  color: var(--el-text-color-secondary);
  font-size: 13px;
  cursor: help;
}

.estimate-trigger:hover,
.estimate-trigger:focus-visible {
  color: var(--el-color-primary);
}

.estimate-panel {
  display: grid;
  gap: 8px;
  max-height: min(440px, calc(100vh - 76px));
  overflow-y: auto;
  font-size: 12px;
  line-height: 1.5;
}

.estimate-panel p {
  margin: 0;
}

.estimate-note {
  color: var(--el-text-color-secondary);
}

.estimate-table {
  width: 100%;
  border-collapse: collapse;
  font-variant-numeric: tabular-nums;
}

.estimate-table th,
.estimate-table td {
  padding: 2px 4px;
  border-bottom: 1px solid var(--el-border-color-lighter);
  text-align: left;
}

.estimate-table th {
  background: var(--el-fill-color-light);
}
</style>
